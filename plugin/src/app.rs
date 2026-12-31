use std::collections::HashMap;
use std::sync::atomic::Ordering;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::STANDARD as BASE64;
use base64::Engine;
use futures_util::{SinkExt, StreamExt};
use serde_json::{json, Value};
use tokio::sync::{mpsc, Notify};
use tokio_tungstenite::tungstenite::Message;

use crate::editor_server::{debug_log, BoxFut, EditorBackend, FullEditorServer};
use crate::models::{
    friendly_action_name, positive_mod, ActionInstance, AppStatus, CaptureResultDto, FocusedItem,
    GroupDto, SelectorItem, SourceDto, ACTION_CAPTURE_ACTIVE, ACTION_COMPANION, ACTION_GROUP,
    ACTION_MASTER, ACTION_MULTIMETER_KEY, ACTION_MULTIMETER_KNOB, ACTION_MUTETOGGLE,
    ACTION_NAVIGATOR, ACTION_SELECTOR, ACTION_SOURCE,
};
use crate::pipe::{NamedPipeClient, PipeEvent};
use crate::renderer::{
    amplitude_to_meter_level, render_capture_active_keypad, render_companion_keypad,
    render_flat_list_knob, render_keypad, render_knob, render_multi_meter,
    render_terminal_tree_knob, volume_percent_to_meter_ceiling, FlatListItem, MultiMeterItem,
    MultiMeterOptions,
};
use crate::win32::{find_app_executable_path, get_foreground_capture_target, is_main_app_running, spawn_main_app_tray};

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Default)]
struct SharedState {
    instances: HashMap<String, ActionInstance>,
    active_inspectors: HashMap<String, String>,
    global_focused: FocusedItem,
    global_browser_edit_mode: bool,
    last_sources_fingerprint: String,
    last_launch_attempt: Option<Instant>,
    last_wake_up_time: Option<Instant>,
}

pub struct PluginApp {
    state: Mutex<SharedState>,
    pipe: Arc<NamedPipeClient>,
    ws_tx: mpsc::UnboundedSender<String>,
    editor_server: Mutex<Option<Arc<FullEditorServer>>>,
}

impl PluginApp {
    pub fn new(ws_tx: mpsc::UnboundedSender<String>) -> Arc<Self> {
        let app = Arc::new(Self {
            state: Mutex::new(SharedState::default()),
            pipe: Arc::new(NamedPipeClient::new()),
            ws_tx,
            editor_server: Mutex::new(None),
        });
        let server = Arc::new(FullEditorServer::new(Arc::clone(&app) as Arc<dyn EditorBackend>));
        if let Ok(mut slot) = app.editor_server.lock() {
            *slot = Some(server);
        }
        app
    }

    fn editor_server(&self) -> Option<Arc<FullEditorServer>> {
        self.editor_server.lock().ok().and_then(|g| g.clone())
    }

    pub fn send_json(&self, obj: &Value) {
        if let Ok(s) = serde_json::to_string(obj) {
            let _ = self.ws_tx.send(s);
        }
    }

    fn set_image(&self, context: &str, data_uri: &str) {
        self.send_json(&json!({
            "event": "setImage",
            "context": context,
            "payload": {
                "image": data_uri,
                "target": 0,
            }
        }));
    }

    fn persist_settings(&self, context: &str, payload: Value) {
        self.send_json(&json!({
            "event": "setSettings",
            "context": context,
            "payload": payload,
        }));
    }

    pub async fn run_with_rx(
        self: &Arc<Self>,
        port: u16,
        plugin_uuid: &str,
        register_event: &str,
        mut ws_out_rx: mpsc::UnboundedReceiver<String>,
    ) -> anyhow::Result<()> {
        let (pipe_tx, mut pipe_rx) = mpsc::unbounded_channel::<PipeEvent>();
        self.pipe.start(pipe_tx);

        let url = format!("ws://127.0.0.1:{port}");
        let (ws_stream, _) = tokio_tungstenite::connect_async(&url).await?;
        let (mut ws_sink, mut ws_source) = ws_stream.split();

        let writer = tokio::spawn(async move {
            while let Some(txt) = ws_out_rx.recv().await {
                if ws_sink.send(Message::Text(txt)).await.is_err() {
                    break;
                }
            }
        });

        self.send_json(&json!({
            "event": register_event,
            "uuid": plugin_uuid,
        }));

        loop {
            tokio::select! {
                Some(pipe_evt) = pipe_rx.recv() => {
                    match pipe_evt {
                        PipeEvent::Status(status) => self.on_app_status_updated(&status),
                        PipeEvent::CaptureResult(res) => self.on_capture_result(res),
                        PipeEvent::ConnectionChanged => self.render_all_instances(true),
                    }
                }
                ws_msg = ws_source.next() => {
                    match ws_msg {
                        Some(Ok(Message::Text(txt))) => {
                            let app = Arc::clone(self);
                            tokio::spawn(async move {
                                app.handle_ws_message(&txt).await;
                            });
                        }
                        Some(Ok(Message::Close(_))) | None | Some(Err(_)) => break,
                        _ => {}
                    }
                }
            }
        }

        self.pipe.shutdown();
        if let Some(srv) = self.editor_server() {
            srv.shutdown();
        }
        writer.abort();
        Ok(())
    }

    async fn ensure_app_running(&self) -> (bool, bool) {
        if self.pipe.is_connected() {
            let recent_wake = self
                .state
                .lock()
                .ok()
                .and_then(|s| s.last_wake_up_time)
                .map(|t| t.elapsed() < Duration::from_millis(1500))
                .unwrap_or(false);
            return (true, !recent_wake);
        }

        if !is_main_app_running() {
            let should_launch = self
                .state
                .lock()
                .ok()
                .map(|mut s| {
                    let ok = s
                        .last_launch_attempt
                        .map(|t| t.elapsed() > Duration::from_secs(5))
                        .unwrap_or(true);
                    if ok {
                        s.last_launch_attempt = Some(Instant::now());
                    }
                    ok
                })
                .unwrap_or(false);

            if should_launch {
                if let Some(exe) = find_app_executable_path() {
                    let _ = spawn_main_app_tray(&exe);
                    debug_log(&format!("Launched WeWillVBAN silently: {}", exe.display()));
                }
            }
        }

        self.pipe.wake_up();
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(3500) {
            if self.pipe.is_connected() && self.pipe.latest_status().is_some() {
                if let Ok(mut s) = self.state.lock() {
                    s.last_wake_up_time = Some(Instant::now());
                }
                return (true, false);
            }
            self.pipe.wake_up();
            tokio::time::sleep(Duration::from_millis(100)).await;
        }

        let is_conn = self.pipe.is_connected();
        if is_conn {
            if let Ok(mut s) = self.state.lock() {
                s.last_wake_up_time = Some(Instant::now());
            }
        }
        (is_conn, false)
    }

    async fn handle_ws_message(self: &Arc<Self>, raw: &str) {
        let Ok(doc) = serde_json::from_str::<Value>(raw) else {
            return;
        };
        let evt = doc.get("event").and_then(Value::as_str).unwrap_or("");
        let action = doc.get("action").and_then(Value::as_str).unwrap_or("");
        let context = doc.get("context").and_then(Value::as_str).unwrap_or("");
        let payload = doc.get("payload");

        if evt != "titleParametersDidChange" && evt != "deviceDidConnect" && evt != "dialRotate" {
            debug_log(&format!("WS evt={evt} action={action} ctx={context}"));
        }

        match evt {
            "willAppear" => {
                let coords = payload.and_then(|p| p.get("coordinates"));
                let row = coords.and_then(|c| c.get("row")).and_then(Value::as_i64).unwrap_or(-1) as i32;
                let col = coords.and_then(|c| c.get("column")).and_then(Value::as_i64).unwrap_or(-1) as i32;
                let controller = payload
                    .and_then(|p| p.get("controller"))
                    .and_then(Value::as_str)
                    .unwrap_or(if action == ACTION_MULTIMETER_KNOB { "Knob" } else { "Keypad" })
                    .to_string();

                let mut inst = ActionInstance::new(context.to_string(), action.to_string(), controller, row, col);
                inst.apply_settings(payload.and_then(|p| p.get("settings")));
                if let Ok(mut st) = self.state.lock() {
                    st.instances.insert(context.to_string(), inst);
                }
                self.render_instance_ctx(context, true);
            }
            "willDisappear" => {
                if let Ok(mut st) = self.state.lock() {
                    if let Some(mut removed) = st.instances.remove(context) {
                        removed.cancel_timers();
                    }
                }
            }
            "didReceiveSettings" => {
                let controller = payload
                    .and_then(|p| p.get("controller"))
                    .and_then(Value::as_str)
                    .unwrap_or(if action == ACTION_MULTIMETER_KNOB { "Knob" } else { "Keypad" })
                    .to_string();
                let settings = payload.and_then(|p| p.get("settings"));
                if let Ok(mut st) = self.state.lock() {
                    let inst = st.instances.entry(context.to_string()).or_insert_with(|| {
                        ActionInstance::new(context.to_string(), action.to_string(), controller, -1, -1)
                    });
                    inst.apply_settings(settings);
                }
                self.render_instance_ctx(context, true);
            }
            "propertyInspectorDidAppear" => {
                if let Ok(mut st) = self.state.lock() {
                    st.active_inspectors.insert(context.to_string(), action.to_string());
                }
                self.send_sources_to_inspector(context, action).await;
            }
            "propertyInspectorDidDisappear" => {
                if let Ok(mut st) = self.state.lock() {
                    st.active_inspectors.remove(context);
                }
            }
            "sendToPlugin" => {
                let req = payload
                    .and_then(|p| p.get("request"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if req.eq_ignore_ascii_case("openFullEditor") {
                    self.trigger_open_full_editor(context, action).await;
                    return;
                }
                if !req.eq_ignore_ascii_case("requestSources") {
                    let settings_node = payload.and_then(|p| p.get("settings")).or(payload);
                    if let Ok(mut st) = self.state.lock() {
                        if let Some(inst) = st.instances.get_mut(context) {
                            inst.apply_settings(settings_node);
                        }
                    }
                    self.render_instance_ctx(context, true);
                } else {
                    self.send_sources_to_inspector(context, action).await;
                }
            }
            "dialRotate" => {
                let ticks = payload
                    .and_then(|p| p.get("ticks"))
                    .and_then(Value::as_i64)
                    .unwrap_or(0) as i32;
                let (connected, was_ready) = self.ensure_app_running().await;
                if !connected || !was_ready {
                    return;
                }
                self.handle_dial_rotate(context, ticks).await;
            }
            "dialDown" => {
                if let Ok(mut st) = self.state.lock() {
                    if let Some(inst) = st.instances.get_mut(context) {
                        inst.dial_down_time = Some(Instant::now());
                    }
                }
            }
            "dialUp" => {
                let (connected, was_ready) = self.ensure_app_running().await;
                if !connected || !was_ready {
                    return;
                }
                self.handle_dial_up(context).await;
            }
            "touchTap" | "keyDown" => {
                let debounced = self
                    .state
                    .lock()
                    .ok()
                    .and_then(|st| {
                        let inst = st.instances.get(context)?;
                        let since_up = inst
                            .last_dial_up_time
                            .map(|t| t.elapsed() < Duration::from_millis(300))
                            .unwrap_or(false);
                        let since_down = inst
                            .dial_down_time
                            .map(|t| t.elapsed() < Duration::from_millis(300))
                            .unwrap_or(false);
                        Some((since_up || since_down, inst.action_uuid.clone()))
                    });
                let Some((skip, uuid)) = debounced else {
                    return;
                };
                if skip {
                    return;
                }
                let (connected, was_ready) = self.ensure_app_running().await;
                if !connected || !was_ready {
                    return;
                }
                if uuid == ACTION_SELECTOR {
                    self.handle_selector_touch_tap(context).await;
                } else {
                    self.handle_dial_up(context).await;
                }
            }
            _ => {}
        }
    }

    async fn handle_selector_touch_tap(&self, context: &str) {
        let status = self.pipe.latest_status();
        let cmd = self.state.lock().ok().and_then(|mut st| {
            let inst = st.instances.get_mut(context)?;
            let items = get_selector_items(inst, status.as_ref());
            if items.is_empty() {
                return None;
            }
            let idx = positive_mod(inst.selector_index, items.len());
            let target = &items[idx];
            let c = toggle_cmd(&target.item_type, &target.id, &target.name);
            if inst.is_editing {
                inst.edit_remaining_seconds = if inst.edit_timeout_seconds > 0 {
                    inst.edit_timeout_seconds
                } else {
                    5
                };
            }
            Some(c)
        });
        if let Some(c) = cmd {
            self.pipe.send_command(&c).await;
            self.render_instance_ctx(context, true);
        }
    }

    async fn handle_dial_rotate(&self, context: &str, ticks: i32) {
        if !self.pipe.is_connected() {
            return;
        }
        let status = self.pipe.latest_status();
        let mut cmds: Vec<Value> = Vec::new();
        let mut render_nav_pair = false;
        let mut render_ctx = false;

        if let Ok(mut st) = self.state.lock() {
            let focused_snapshot = st.global_focused.clone();
            let browser_edit = st.global_browser_edit_mode;
            let Some(inst) = st.instances.get_mut(context) else {
                return;
            };
            let step = if inst.volume_step > 0 { inst.volume_step } else { 2 };
            let delta = (ticks * step) as f32 / 100.0;

            match inst.action_uuid.as_str() {
                ACTION_GROUP => {
                    cmds.push(json!({
                        "action": "setGroupVolume",
                        "groupId": inst.target_group_id,
                        "groupName": inst.target_group_name,
                        "delta": delta,
                    }));
                }
                ACTION_SOURCE => {
                    cmds.push(json!({
                        "action": "setSourceVolume",
                        "sourceId": inst.target_source_id,
                        "sourceName": inst.target_source_name,
                        "delta": delta,
                    }));
                }
                ACTION_NAVIGATOR => {
                    if inst.is_inline_vol_mode || browser_edit {
                        if let Some(c) = vol_cmd(&focused_snapshot.item_type, &focused_snapshot.id, &focused_snapshot.name, delta) {
                            cmds.push(c);
                        }
                        if inst.is_inline_vol_mode && inst.nav_vol_timeout_seconds > 0 {
                            inst.edit_remaining_seconds = inst.nav_vol_timeout_seconds;
                        }
                        render_nav_pair = true;
                    } else if inst.nav_scroll_action == "volume" {
                        if let Some(c) = vol_cmd(&focused_snapshot.item_type, &focused_snapshot.id, &focused_snapshot.name, delta) {
                            cmds.push(c);
                        }
                        render_nav_pair = true;
                    } else if inst.nav_scroll_action != "none" {
                        if let Some(new_focus) = step_navigator_selection(inst, status.as_ref(), ticks) {
                            st.global_focused = new_focus;
                        }
                        render_nav_pair = true;
                    }
                }
                ACTION_COMPANION => {
                    if !focused_snapshot.id.is_empty() {
                        if let Some(c) = vol_cmd(&focused_snapshot.item_type, &focused_snapshot.id, &focused_snapshot.name, delta) {
                            cmds.push(c);
                        }
                    }
                }
                ACTION_SELECTOR => {
                    let items = get_selector_items(inst, status.as_ref());
                    if !items.is_empty() {
                        let idx = positive_mod(inst.selector_index, items.len());
                        let target = &items[idx];
                        if inst.is_editing {
                            if target.is_muted {
                                inst.is_editing = false;
                                inst.cancel_timers();
                                inst.selector_index = positive_mod(inst.selector_index + ticks, items.len()) as i32;
                            } else {
                                if let Some(c) = vol_cmd(&target.item_type, &target.id, &target.name, delta) {
                                    cmds.push(c);
                                }
                                inst.edit_remaining_seconds = if inst.edit_timeout_seconds > 0 {
                                    inst.edit_timeout_seconds
                                } else {
                                    5
                                };
                            }
                        } else {
                            inst.selector_index = positive_mod(inst.selector_index + ticks, items.len()) as i32;
                        }
                        render_ctx = true;
                    }
                }
                ACTION_MUTETOGGLE => {
                    let items = get_selector_items(inst, status.as_ref());
                    for it in items {
                        if let Some(c) = vol_cmd(&it.item_type, &it.id, &it.name, delta) {
                            cmds.push(c);
                        }
                    }
                }
                ACTION_MULTIMETER_KNOB => {
                    let items = get_multi_meter_items(inst, status.as_ref());
                    if !items.is_empty() {
                        let idx = positive_mod(inst.multi_meter_selected_index, items.len());
                        let target = &items[idx];
                        if inst.is_editing {
                            if let Some(c) = vol_cmd(&target.item_type, &target.id, &target.name, delta) {
                                cmds.push(c);
                            }
                            inst.edit_remaining_seconds = if inst.edit_timeout_seconds > 0 {
                                inst.edit_timeout_seconds
                            } else {
                                5
                            };
                            render_ctx = true;
                        } else if inst.mm_scroll_action == "volume" {
                            if let Some(c) = vol_cmd(&target.item_type, &target.id, &target.name, delta) {
                                cmds.push(c);
                            }
                            render_ctx = true;
                        } else if inst.mm_scroll_action != "none" {
                            inst.multi_meter_selected_index = positive_mod(inst.multi_meter_selected_index + ticks, items.len()) as i32;
                            render_ctx = true;
                        }
                    }
                }
                _ => {}
            }
        }

        for c in cmds {
            self.pipe.send_command(&c).await;
        }
        if render_nav_pair {
            self.render_all_nav_and_companion(true);
        } else if render_ctx {
            self.render_instance_ctx(context, true);
        }
    }

    async fn handle_dial_up(self: &Arc<Self>, context: &str) {
        if !self.pipe.is_connected() {
            return;
        }
        let status = self.pipe.latest_status();
        let meta = self.state.lock().ok().and_then(|mut st| {
            let inst = st.instances.get_mut(context)?;
            inst.last_dial_up_time = Some(Instant::now());
            Some((
                inst.action_uuid.clone(),
                inst.controller.clone(),
                inst.target_group_id.clone(),
                inst.target_group_name.clone(),
                inst.target_source_id.clone(),
                inst.target_source_name.clone(),
                inst.companion_key_behavior.clone(),
                inst.is_inline_vol_mode,
                inst.entered_inline_via.clone(),
                inst.nav_single_click.clone(),
                inst.nav_double_click.clone(),
                inst.nav_triple_click.clone(),
                st.global_browser_edit_mode,
                st.global_focused.clone(),
            ))
        });
        let Some((
            uuid,
            controller,
            grp_id,
            grp_name,
            src_id,
            src_name,
            comp_key,
            is_inline,
            entered_via,
            nav_s,
            nav_d,
            nav_t,
            browser_edit,
            focused,
        )) = meta
        else {
            return;
        };

        match uuid.as_str() {
            ACTION_GROUP => {
                self.pipe.send_command(&json!({
                    "action": "toggleGroupMute",
                    "groupId": grp_id,
                    "groupName": grp_name,
                })).await;
            }
            ACTION_SOURCE => {
                self.pipe.send_command(&json!({
                    "action": "toggleSourceMute",
                    "sourceId": src_id,
                    "sourceName": src_name,
                })).await;
            }
            ACTION_NAVIGATOR => {
                if browser_edit && !is_inline {
                    if !focused.id.is_empty() {
                        self.pipe.send_command(&toggle_cmd(&focused.item_type, &focused.id, &focused.name)).await;
                    }
                    self.render_all_nav_and_companion(true);
                    return;
                }
                let s_act = if is_inline {
                    if entered_via == "single" { "openVolumeOverlay" } else { "toggleMute" }
                } else {
                    nav_s.as_str()
                };
                let d_act = if is_inline {
                    if entered_via == "double" { "openVolumeOverlay" } else { nav_d.as_str() }
                } else {
                    nav_d.as_str()
                };
                let t_act = if is_inline {
                    if entered_via == "triple" { "openVolumeOverlay" } else { nav_t.as_str() }
                } else {
                    nav_t.as_str()
                };
                self.handle_multi_click(context, s_act, d_act, t_act, false).await;
            }
            ACTION_COMPANION => {
                if controller == "Keypad" {
                    if comp_key == "displayOnly" {
                        return;
                    }
                    if comp_key == "toggleBrowserEdit" {
                        if let Ok(mut st) = self.state.lock() {
                            st.global_browser_edit_mode = !st.global_browser_edit_mode;
                        }
                        self.render_all_nav_and_companion(true);
                        return;
                    }
                }
                if !focused.id.is_empty() {
                    self.pipe.send_command(&toggle_cmd(&focused.item_type, &focused.id, &focused.name)).await;
                }
                self.render_all_nav_and_companion(true);
            }
            ACTION_SELECTOR => {
                let mut cmd: Option<Value> = None;
                let mut start_timer = false;
                if let Ok(mut st) = self.state.lock() {
                    if let Some(inst) = st.instances.get_mut(context) {
                        let items = get_selector_items(inst, status.as_ref());
                        if !items.is_empty() {
                            let idx = positive_mod(inst.selector_index, items.len());
                            let target = &items[idx];
                            if inst.is_editing {
                                cmd = Some(toggle_cmd(&target.item_type, &target.id, &target.name));
                                inst.edit_remaining_seconds = if inst.edit_timeout_seconds > 0 {
                                    inst.edit_timeout_seconds
                                } else {
                                    5
                                };
                            } else {
                                inst.is_editing = true;
                                start_timer = true;
                            }
                        }
                    }
                }
                if let Some(c) = cmd {
                    self.pipe.send_command(&c).await;
                }
                if start_timer {
                    self.start_selector_timeout(context);
                }
                self.render_instance_ctx(context, true);
            }
            ACTION_MUTETOGGLE => {
                let cmds: Vec<Value> = self
                    .state
                    .lock()
                    .ok()
                    .map(|st| {
                        let Some(inst) = st.instances.get(context) else {
                            return Vec::new();
                        };
                        let items = get_selector_items(inst, status.as_ref());
                        let should_mute = items.iter().any(|it| !it.is_muted);
                        items
                            .into_iter()
                            .filter(|it| it.is_muted != should_mute)
                            .map(|it| toggle_cmd(&it.item_type, &it.id, &it.name))
                            .collect()
                    })
                    .unwrap_or_default();
                for c in cmds {
                    self.pipe.send_command(&c).await;
                }
            }
            ACTION_MASTER => {
                self.pipe.send_command(&json!({ "action": "masterMute" })).await;
            }
            ACTION_MULTIMETER_KEY => {
                self.execute_multi_meter_key_click(context).await;
            }
            ACTION_MULTIMETER_KNOB => {
                self.execute_multi_meter_knob_click(context).await;
            }
            ACTION_CAPTURE_ACTIVE => {
                self.execute_capture_active_click(context).await;
            }
            _ => {}
        }
    }

    async fn execute_capture_active_click(self: &Arc<Self>, context: &str) {
        let status = self.pipe.latest_status();
        let info = self.state.lock().ok().and_then(|st| {
            let inst = st.instances.get(context)?;
            let mut gid = inst.target_group_id.clone();
            let mut gname = inst.target_group_name.clone();
            if gid.is_empty() && gname.is_empty() {
                if let Some(s) = &status {
                    if let Some(def_grp) = s
                        .groups
                        .iter()
                        .find(|g| g.name.to_ascii_lowercase().contains("game"))
                        .or_else(|| s.groups.first())
                    {
                        gid = def_grp.id.clone();
                        gname = def_grp.name.clone();
                    }
                }
            }
            Some((
                inst.capture_mode.clone(),
                inst.capture_latched_source_id.clone(),
                inst.capture_latched_process_name.clone(),
                inst.capture_latched_group_id.clone(),
                gid,
                gname,
            ))
        });
        let Some((mode, latched_src, latched_proc, latched_gid, gid, gname)) = info else {
            return;
        };

        if mode == "latchToggle" && (!latched_src.is_empty() || !latched_proc.is_empty()) {
            self.pipe
                .send_command(&json!({
                    "action": "removesource",
                    "context": context,
                    "groupId": if !latched_gid.is_empty() { latched_gid } else { gid },
                    "sourceId": latched_src,
                    "processName": latched_proc,
                }))
                .await;
            return;
        }

        let (pid, proc_name) = tokio::task::spawn_blocking(get_foreground_capture_target)
            .await
            .unwrap_or((0, String::new()));
        if pid == 0 || proc_name.is_empty() {
            self.show_capture_flash(context, "error", "NO APP", 1800);
            return;
        }

        let action_name = if mode == "latchToggle" {
            "addprocesssource"
        } else {
            "toggleprocesssource"
        };
        self.pipe
            .send_command(&json!({
                "action": action_name,
                "context": context,
                "groupId": gid,
                "groupName": gname,
                "processId": pid,
                "processName": proc_name,
            }))
            .await;
    }

    fn show_capture_flash(self: &Arc<Self>, context: &str, state: &str, title: &str, duration_ms: u64) {
        let until = Instant::now() + Duration::from_millis(duration_ms);
        if let Ok(mut st) = self.state.lock() {
            if let Some(inst) = st.instances.get_mut(context) {
                inst.capture_flash_state = state.to_string();
                inst.capture_flash_title = title.to_string();
                inst.capture_flash_until = Some(until);
            }
        }
        self.render_instance_ctx(context, true);

        let app = Arc::clone(self);
        let ctx = context.to_string();
        tokio::spawn(async move {
            tokio::time::sleep(Duration::from_millis(duration_ms + 40)).await;
            let clear = app
                .state
                .lock()
                .ok()
                .map(|mut st| {
                    if let Some(inst) = st.instances.get_mut(&ctx) {
                        if inst.capture_flash_until.map(|t| Instant::now() >= t).unwrap_or(true) {
                            inst.capture_flash_state.clear();
                            inst.capture_flash_title.clear();
                            inst.capture_flash_until = None;
                            return true;
                        }
                    }
                    false
                })
                .unwrap_or(false);
            if clear {
                app.render_instance_ctx(&ctx, true);
            }
        });
    }

    fn on_capture_result(self: &Arc<Self>, res: CaptureResultDto) {
        if res.context.is_empty() {
            return;
        }
        if !res.success {
            self.show_capture_flash(&res.context, "error", "FAILED", 2000);
            return;
        }

        let action = self.state.lock().ok().and_then(|mut st| {
            let inst = st.instances.get_mut(&res.context)?;
            if inst.capture_mode == "latchToggle" {
                if res.op == "added" {
                    inst.capture_latched_source_id = res.source_id.clone();
                    inst.capture_latched_process_name = res.process_name.clone();
                    inst.capture_latched_group_id = res.group_id.clone();
                    inst.capture_latched_at = Some(Instant::now());
                    return Some((true, Some(inst.serialize_settings()), "", String::new(), 0u64));
                } else {
                    let removed_name = if !res.process_name.is_empty() {
                        res.process_name.clone()
                    } else {
                        inst.capture_latched_process_name.clone()
                    };
                    inst.capture_latched_source_id.clear();
                    inst.capture_latched_process_name.clear();
                    inst.capture_latched_group_id.clear();
                    inst.capture_latched_at = None;
                    let label = if removed_name.is_empty() {
                        "CLEARED".to_string()
                    } else {
                        removed_name
                    };
                    return Some((false, Some(inst.serialize_settings()), "removed", label, 1600));
                }
            } else if res.op == "added" {
                return Some((false, None, "added", res.process_name.clone(), 2200));
            } else if res.op == "removed" {
                return Some((false, None, "removed", res.process_name.clone(), 2200));
            }
            None
        });

        if let Some((render_now, persist, flash_state, flash_title, ms)) = action {
            if let Some(p) = persist {
                self.persist_settings(&res.context, p);
            }
            if render_now {
                self.render_instance_ctx(&res.context, true);
            } else if !flash_state.is_empty() {
                self.show_capture_flash(&res.context, flash_state, &flash_title, ms);
            }
        }
    }

    async fn execute_multi_meter_key_click(&self, context: &str) {
        let status = self.pipe.latest_status();
        let cmds: Vec<Value> = self
            .state
            .lock()
            .ok()
            .map(|mut st| {
                let Some(inst) = st.instances.get_mut(context) else {
                    return Vec::new();
                };
                match inst.key_click_behavior.as_str() {
                    "muteMaster" => vec![json!({ "action": "masterMute" })],
                    "muteSpecific" if !inst.click_targets.is_empty() => {
                        let resolved = resolve_targets(&inst.click_targets, status.as_ref());
                        let should_mute = resolved.iter().any(|it| !it.is_muted);
                        resolved
                            .into_iter()
                            .filter(|it| it.is_muted != should_mute)
                            .map(|it| toggle_cmd(&it.item_type, &it.id, &it.name))
                            .collect()
                    }
                    _ => {
                        let items = get_multi_meter_items(inst, status.as_ref());
                        let should_mute = items.iter().any(|it| !it.is_muted);
                        items
                            .into_iter()
                            .filter(|it| it.is_muted != should_mute)
                            .map(|it| toggle_cmd(&it.item_type, &it.id, &it.name))
                            .collect()
                    }
                }
            })
            .unwrap_or_default();

        for c in cmds {
            self.pipe.send_command(&c).await;
        }
    }

    async fn execute_multi_meter_knob_click(self: &Arc<Self>, context: &str) {
        let exiting = self
            .state
            .lock()
            .ok()
            .map(|mut st| {
                if let Some(inst) = st.instances.get_mut(context) {
                    if inst.is_editing {
                        inst.is_editing = false;
                        inst.cancel_timers();
                        return Some(None);
                    }
                    return Some(Some((
                        inst.mm_single_click.clone(),
                        inst.mm_double_click.clone(),
                        inst.mm_triple_click.clone(),
                    )));
                }
                None
            })
            .flatten();

        match exiting {
            Some(None) => self.render_instance_ctx(context, true),
            Some(Some((s, d, t))) => self.handle_multi_click(context, &s, &d, &t, true).await,
            None => {}
        }
    }

    async fn handle_multi_click(
        self: &Arc<Self>,
        context: &str,
        single_act: &str,
        double_act: &str,
        triple_act: &str,
        is_mm: bool,
    ) {
        let has_double = !double_act.is_empty() && double_act != "none";
        let has_triple = !triple_act.is_empty() && triple_act != "none";

        if !has_double && !has_triple {
            self.dispatch_gesture(context, single_act, "single", is_mm).await;
            return;
        }

        let decision = self.state.lock().ok().and_then(|mut st| {
            let inst = st.instances.get_mut(context)?;
            if let Some(n) = inst.multi_click_cancel.take() {
                n.notify_waiters();
            }
            inst.pending_click_count += 1;
            inst.multi_click_gen = inst.multi_click_gen.wrapping_add(1);
            let gen = inst.multi_click_gen;

            if inst.pending_click_count >= 3 || (inst.pending_click_count == 2 && !has_triple) {
                let count = inst.pending_click_count;
                inst.pending_click_count = 0;
                Some((Some(count), gen, None))
            } else {
                let notify = Arc::new(Notify::new());
                inst.multi_click_cancel = Some(Arc::clone(&notify));
                Some((None, gen, Some(notify)))
            }
        });

        let Some((immediate, gen, maybe_notify)) = decision else {
            return;
        };

        if let Some(count) = immediate {
            let (act, via) = if count >= 3 {
                (triple_act, "triple")
            } else {
                (double_act, "double")
            };
            self.dispatch_gesture(context, act, via, is_mm).await;
            return;
        }

        if let Some(cancel) = maybe_notify {
            let app = Arc::clone(self);
            let ctx = context.to_string();
            let s_act = single_act.to_string();
            let d_act = double_act.to_string();
            let t_act = triple_act.to_string();
            tokio::spawn(async move {
                tokio::select! {
                    _ = cancel.notified() => {}
                    _ = tokio::time::sleep(Duration::from_millis(275)) => {
                        let count = app.state.lock().ok().and_then(|mut st| {
                            let inst = st.instances.get_mut(&ctx)?;
                            if inst.multi_click_gen != gen {
                                return None;
                            }
                            let c = inst.pending_click_count;
                            inst.pending_click_count = 0;
                            inst.multi_click_cancel = None;
                            Some(c)
                        });
                        match count {
                            Some(1) => app.dispatch_gesture(&ctx, &s_act, "single", is_mm).await,
                            Some(2) => app.dispatch_gesture(&ctx, &d_act, "double", is_mm).await,
                            Some(n) if n >= 3 => app.dispatch_gesture(&ctx, &t_act, "triple", is_mm).await,
                            _ => {}
                        }
                    }
                }
            });
        }
    }

    async fn dispatch_gesture(self: &Arc<Self>, context: &str, act: &str, via: &str, is_mm: bool) {
        if is_mm {
            self.execute_mm_gesture(context, act).await;
        } else {
            self.execute_nav_gesture(context, act, via).await;
        }
    }

    async fn execute_mm_gesture(self: &Arc<Self>, context: &str, gesture_action: &str) {
        if !self.pipe.is_connected() {
            return;
        }
        let status = self.pipe.latest_status();
        let mut cmd: Option<Value> = None;
        let mut start_timer = false;

        if let Ok(mut st) = self.state.lock() {
            if let Some(inst) = st.instances.get_mut(context) {
                match gesture_action {
                    "none" => {}
                    "toggleMute" => {
                        let items = get_multi_meter_items(inst, status.as_ref());
                        if !items.is_empty() {
                            let idx = positive_mod(inst.multi_meter_selected_index, items.len());
                            let t = &items[idx];
                            cmd = Some(toggle_cmd(&t.item_type, &t.id, &t.name));
                        }
                    }
                    "toggleEdit" => {
                        if inst.is_editing {
                            inst.is_editing = false;
                            inst.cancel_timers();
                        } else {
                            inst.is_editing = true;
                            start_timer = true;
                        }
                    }
                    "masterMute" => cmd = Some(json!({ "action": "masterMute" })),
                    "nextItem" | "prevItem" => {
                        let items = get_multi_meter_items(inst, status.as_ref());
                        if !items.is_empty() {
                            let delta = if gesture_action == "nextItem" { 1 } else { -1 };
                            inst.multi_meter_selected_index =
                                positive_mod(inst.multi_meter_selected_index + delta, items.len()) as i32;
                        }
                    }
                    "backToRoot" => {
                        if inst.mm_in_subfolder {
                            inst.mm_in_subfolder = false;
                            inst.mm_subfolder_group_id.clear();
                            inst.mm_subfolder_group_name.clear();
                            inst.multi_meter_selected_index = inst.mm_subfolder_saved_index;
                            inst.is_editing = false;
                            inst.cancel_timers();
                        }
                    }
                    "enterSubfolder" => {
                        if inst.mm_in_subfolder {
                            inst.mm_in_subfolder = false;
                            inst.mm_subfolder_group_id.clear();
                            inst.mm_subfolder_group_name.clear();
                            inst.multi_meter_selected_index = inst.mm_subfolder_saved_index;
                            inst.is_editing = false;
                            inst.cancel_timers();
                        } else {
                            let items = get_multi_meter_items(inst, status.as_ref());
                            if !items.is_empty() {
                                let idx = positive_mod(inst.multi_meter_selected_index, items.len());
                                let target = &items[idx];
                                let entered = if target.item_type == "group" {
                                    status
                                        .as_ref()
                                        .and_then(|s| s.groups.iter().find(|g| g.id.eq_ignore_ascii_case(&target.id)))
                                        .filter(|g| !g.sources.is_empty())
                                        .map(|g| (g.id.clone(), g.name.clone()))
                                } else {
                                    None
                                };
                                if let Some((gid, gname)) = entered {
                                    inst.mm_subfolder_saved_index = idx as i32;
                                    inst.mm_in_subfolder = true;
                                    inst.mm_subfolder_group_id = gid;
                                    inst.mm_subfolder_group_name = gname;
                                    inst.multi_meter_selected_index = 0;
                                    inst.is_editing = false;
                                    inst.cancel_timers();
                                } else {
                                    let fb = if target.item_type == "group" {
                                        inst.empty_folder_action.clone()
                                    } else {
                                        inst.source_fallback_action.clone()
                                    };
                                    if fb == "edit" {
                                        inst.is_editing = true;
                                        start_timer = true;
                                    } else if fb == "mute" {
                                        cmd = Some(toggle_cmd(&target.item_type, &target.id, &target.name));
                                    }
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        }

        if let Some(c) = cmd {
            self.pipe.send_command(&c).await;
        }
        if start_timer {
            self.start_selector_timeout(context);
        }
        self.render_instance_ctx(context, true);
    }

    async fn execute_nav_gesture(self: &Arc<Self>, context: &str, gesture_action: &str, via: &str) {
        if !self.pipe.is_connected() {
            return;
        }
        let status = self.pipe.latest_status();
        let mut cmd: Option<Value> = None;
        let mut start_vol_timer = false;

        if let Ok(mut st) = self.state.lock() {
            let focused = st.global_focused.clone();
            let mut new_focus: Option<FocusedItem> = None;

            if let Some(inst) = st.instances.get_mut(context) {
                match gesture_action {
                    "none" => {}
                    "nextItem" => new_focus = step_navigator_selection(inst, status.as_ref(), 1),
                    "prevItem" => new_focus = step_navigator_selection(inst, status.as_ref(), -1),
                    "enterExit" => {
                        if inst.nav_mode == "tree" {
                            if !inst.in_group {
                                let groups = get_filtered_groups(inst, status.as_ref());
                                if !groups.is_empty() {
                                    let idx = positive_mod(inst.root_group_index, groups.len());
                                    inst.root_group_index = idx as i32;
                                    let g = groups[idx];
                                    let sources = get_filtered_sources_for_group(inst, g);
                                    if !sources.is_empty() {
                                        inst.in_group = true;
                                        inst.current_group_id = g.id.clone();
                                        inst.child_source_index = 0;
                                        new_focus = Some(FocusedItem {
                                            item_type: "source".into(),
                                            id: sources[0].id.clone(),
                                            name: sources[0].name.clone(),
                                            group_name: g.name.clone(),
                                        });
                                    } else if inst.empty_folder_action == "edit" {
                                        inst.is_inline_vol_mode = true;
                                        inst.entered_inline_via = via.to_string();
                                        if inst.nav_vol_timeout_seconds > 0 {
                                            start_vol_timer = true;
                                        }
                                    } else if inst.empty_folder_action == "mute" && !focused.id.is_empty() {
                                        cmd = Some(toggle_cmd(&focused.item_type, &focused.id, &focused.name));
                                    }
                                }
                            } else {
                                inst.in_group = false;
                                let groups = get_filtered_groups(inst, status.as_ref());
                                if !groups.is_empty() {
                                    let idx = positive_mod(inst.root_group_index, groups.len());
                                    inst.root_group_index = idx as i32;
                                    let g = groups[idx];
                                    new_focus = Some(FocusedItem {
                                        item_type: "group".into(),
                                        id: g.id.clone(),
                                        name: g.name.clone(),
                                        group_name: String::new(),
                                    });
                                }
                            }
                        }
                    }
                    "backToRoot" => {
                        if inst.nav_mode == "tree" && inst.in_group {
                            inst.in_group = false;
                            let groups = get_filtered_groups(inst, status.as_ref());
                            if !groups.is_empty() {
                                let idx = positive_mod(inst.root_group_index, groups.len());
                                inst.root_group_index = idx as i32;
                                let g = groups[idx];
                                new_focus = Some(FocusedItem {
                                    item_type: "group".into(),
                                    id: g.id.clone(),
                                    name: g.name.clone(),
                                    group_name: String::new(),
                                });
                            }
                        }
                    }
                    "toggleMute" => {
                        if !focused.id.is_empty() {
                            cmd = Some(toggle_cmd(&focused.item_type, &focused.id, &focused.name));
                        }
                    }
                    "masterMute" => cmd = Some(json!({ "action": "masterMute" })),
                    "openVolumeOverlay" => {
                        if inst.is_inline_vol_mode {
                            inst.is_inline_vol_mode = false;
                            inst.entered_inline_via.clear();
                            inst.cancel_timers();
                        } else {
                            inst.is_inline_vol_mode = true;
                            inst.entered_inline_via = via.to_string();
                            if inst.nav_vol_timeout_seconds > 0 {
                                start_vol_timer = true;
                            }
                        }
                    }
                    _ => {}
                }
            }

            if let Some(f) = new_focus {
                st.global_focused = f;
            }
        }

        if let Some(c) = cmd {
            self.pipe.send_command(&c).await;
        }
        if start_vol_timer {
            self.start_nav_vol_timeout(context);
        }
        self.render_all_nav_and_companion(true);
    }

    fn start_selector_timeout(self: &Arc<Self>, context: &str) {
        let setup = self.state.lock().ok().and_then(|mut st| {
            let inst = st.instances.get_mut(context)?;
            if let Some(n) = inst.timeout_cancel.take() {
                n.notify_waiters();
            }
            let notify = Arc::new(Notify::new());
            inst.timeout_cancel = Some(Arc::clone(&notify));
            inst.timeout_generation = inst.timeout_generation.wrapping_add(1);
            inst.edit_remaining_seconds = if inst.edit_timeout_seconds > 0 {
                inst.edit_timeout_seconds
            } else {
                5
            };
            Some((notify, inst.timeout_generation))
        });
        let Some((cancel, gen)) = setup else {
            return;
        };

        let app = Arc::clone(self);
        let ctx = context.to_string();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = cancel.notified() => break,
                    _ = tokio::time::sleep(Duration::from_secs(1)) => {
                        let done = app.state.lock().ok().and_then(|mut st| {
                            let inst = st.instances.get_mut(&ctx)?;
                            if inst.timeout_generation != gen {
                                return None;
                            }
                            if inst.edit_remaining_seconds > 0 {
                                inst.edit_remaining_seconds -= 1;
                            }
                            if inst.edit_remaining_seconds == 0 {
                                inst.is_editing = false;
                                inst.timeout_cancel = None;
                                Some(true)
                            } else {
                                Some(false)
                            }
                        });
                        match done {
                            Some(true) => {
                                app.render_instance_ctx(&ctx, true);
                                break;
                            }
                            Some(false) => app.render_instance_ctx(&ctx, true),
                            None => break,
                        }
                    }
                }
            }
        });
    }

    fn start_nav_vol_timeout(self: &Arc<Self>, context: &str) {
        let setup = self.state.lock().ok().and_then(|mut st| {
            let inst = st.instances.get_mut(context)?;
            if let Some(n) = inst.timeout_cancel.take() {
                n.notify_waiters();
            }
            let notify = Arc::new(Notify::new());
            inst.timeout_cancel = Some(Arc::clone(&notify));
            inst.timeout_generation = inst.timeout_generation.wrapping_add(1);
            inst.edit_remaining_seconds = if inst.nav_vol_timeout_seconds > 0 {
                inst.nav_vol_timeout_seconds
            } else {
                5
            };
            Some((notify, inst.timeout_generation))
        });
        let Some((cancel, gen)) = setup else {
            return;
        };

        let app = Arc::clone(self);
        let ctx = context.to_string();
        tokio::spawn(async move {
            loop {
                tokio::select! {
                    _ = cancel.notified() => break,
                    _ = tokio::time::sleep(Duration::from_secs(1)) => {
                        let done = app.state.lock().ok().and_then(|mut st| {
                            let inst = st.instances.get_mut(&ctx)?;
                            if inst.timeout_generation != gen {
                                return None;
                            }
                            if inst.edit_remaining_seconds > 0 {
                                inst.edit_remaining_seconds -= 1;
                            }
                            if inst.edit_remaining_seconds == 0 {
                                inst.is_inline_vol_mode = false;
                                inst.entered_inline_via.clear();
                                inst.timeout_cancel = None;
                                Some(true)
                            } else {
                                Some(false)
                            }
                        });
                        match done {
                            Some(true) => {
                                app.render_all_nav_and_companion(true);
                                break;
                            }
                            Some(false) => app.render_instance_ctx(&ctx, true),
                            None => break,
                        }
                    }
                }
            }
        });
    }

    async fn trigger_open_full_editor(&self, context: &str, action: &str) {
        if let Ok(mut st) = self.state.lock() {
            st.instances.entry(context.to_string()).or_insert_with(|| {
                ActionInstance::new(
                    context.to_string(),
                    action.to_string(),
                    if action == ACTION_MULTIMETER_KNOB { "Knob" } else { "Keypad" }.to_string(),
                    -1,
                    -1,
                )
            });
        }
        let Some(srv) = self.editor_server() else {
            return;
        };
        let (url, launched, err) = srv.open_in_browser_arc(context).await;
        if !launched {
            self.send_json(&json!({
                "event": "openUrl",
                "payload": { "url": url },
            }));
        }
        self.send_json(&json!({
            "event": "sendToPropertyInspector",
            "action": action,
            "context": context,
            "payload": {
                "editorOpened": true,
                "launched": launched,
                "editorUrl": url,
                "error": err.unwrap_or_default(),
            }
        }));
    }

    async fn send_sources_to_inspector(&self, context: &str, action_uuid: &str) {
        let status = self.pipe.latest_status();
        let mut payload = json!({
            "groups": build_groups_json(status.as_ref()),
        });
        if let Some(srv) = self.editor_server() {
            let (editor_url, open_api, save_api) = srv.get_endpoints_arc(context).await;
            payload["editorUrl"] = json!(editor_url);
            payload["editorOpenApiUrl"] = json!(open_api);
            payload["editorSaveApiUrl"] = json!(save_api);
        }
        let mut obj = json!({
            "event": "sendToPropertyInspector",
            "context": context,
            "payload": payload,
        });
        if !action_uuid.is_empty() {
            obj["action"] = json!(action_uuid);
        }
        self.send_json(&obj);
    }

    fn on_app_status_updated(self: &Arc<Self>, status: &AppStatus) {
        self.render_all_instances(false);

        let to_notify: Vec<(String, String)> = self
            .state
            .lock()
            .ok()
            .and_then(|mut st| {
                if st.active_inspectors.is_empty() {
                    return None;
                }
                let fp = status
                    .groups
                    .iter()
                    .map(|g| {
                        let srcs = g
                            .sources
                            .iter()
                            .map(|s| format!("{}:{}", s.id, s.name))
                            .collect::<Vec<_>>()
                            .join(",");
                        format!("{}:{}:[{}]", g.id, g.name, srcs)
                    })
                    .collect::<Vec<_>>()
                    .join("|");
                if fp == st.last_sources_fingerprint {
                    return None;
                }
                st.last_sources_fingerprint = fp;
                Some(
                    st.active_inspectors
                        .iter()
                        .map(|(k, v)| (k.clone(), v.clone()))
                        .collect(),
                )
            })
            .unwrap_or_default();

        for (ctx, act) in to_notify {
            let app = Arc::clone(self);
            tokio::spawn(async move {
                app.send_sources_to_inspector(&ctx, &act).await;
            });
        }
    }

    fn render_all_instances(&self, force: bool) {
        let ctxs: Vec<String> = self
            .state
            .lock()
            .ok()
            .map(|st| st.instances.keys().cloned().collect())
            .unwrap_or_default();
        for ctx in ctxs {
            self.render_instance_ctx(&ctx, force);
        }
    }

    fn render_all_nav_and_companion(&self, force: bool) {
        let ctxs: Vec<String> = self
            .state
            .lock()
            .ok()
            .map(|st| {
                st.instances
                    .values()
                    .filter(|i| i.action_uuid == ACTION_NAVIGATOR || i.action_uuid == ACTION_COMPANION)
                    .map(|i| i.context.clone())
                    .collect()
            })
            .unwrap_or_default();
        for ctx in ctxs {
            self.render_instance_ctx(&ctx, force);
        }
    }

    fn render_instance_ctx(&self, context: &str, force: bool) {
        let status = self.pipe.latest_status();
        let is_connected = self.pipe.is_connected();

        let (uri, in_flight, dirty, last_ms_ref) = {
            let Ok(mut st) = self.state.lock() else {
                return;
            };
            let any_nav_editing = st.global_browser_edit_mode
                || st.instances.values().any(|x| x.action_uuid == ACTION_NAVIGATOR && x.is_inline_vol_mode);
            let focused_clone = st.global_focused.clone();
            let browser_edit = st.global_browser_edit_mode;
            let Some(inst) = st.instances.get_mut(context) else {
                return;
            };

            if !force {
                let is_meter = matches!(
                    inst.action_uuid.as_str(),
                    ACTION_MULTIMETER_KEY
                        | ACTION_MULTIMETER_KNOB
                        | ACTION_GROUP
                        | ACTION_SOURCE
                        | ACTION_COMPANION
                        | ACTION_CAPTURE_ACTIVE
                );
                if is_meter && (now_ms() - inst.last_meter_render_ms.load(Ordering::Relaxed)) < 75 {
                    return;
                }
            }

            if inst
                .render_in_flight
                .compare_exchange(false, true, Ordering::AcqRel, Ordering::Relaxed)
                .is_err()
            {
                inst.render_dirty.store(true, Ordering::Release);
                return;
            }
            inst.render_dirty.store(false, Ordering::Release);
            inst.last_meter_render_ms.store(now_ms(), Ordering::Relaxed);

            let (rendered, new_focus) = render_data_uri_for_instance(
                inst,
                status.as_ref(),
                is_connected,
                &focused_clone,
                browser_edit,
                any_nav_editing,
            );
            let changed = !rendered.is_empty() && rendered != inst.last_rendered_uri;
            if changed {
                inst.last_rendered_uri = rendered.clone();
            }
            let inf = Arc::clone(&inst.render_in_flight);
            let drt = Arc::clone(&inst.render_dirty);
            let lms = Arc::clone(&inst.last_meter_render_ms);
            if let Some(f) = new_focus {
                st.global_focused = f;
            }
            (if changed { Some(rendered) } else { None }, inf, drt, lms)
        };

        if let Some(u) = uri {
            self.set_image(context, &u);
        }

        let need_rerun = dirty.swap(false, Ordering::AcqRel);
        in_flight.store(false, Ordering::Release);
        let _ = lms_touch(last_ms_ref);
        if need_rerun {
            self.render_instance_ctx(context, true);
        }
    }
}

fn lms_touch(_: Arc<std::sync::atomic::AtomicI64>) {}

impl EditorBackend for PluginApp {
    fn get_state_json(&self, ctx: &str) -> Option<Value> {
        let status = self.pipe.latest_status();
        let is_connected = self.pipe.is_connected();
        let mut st = self.state.lock().ok()?;
        let any_nav_editing = st.global_browser_edit_mode
            || st.instances.values().any(|x| x.action_uuid == ACTION_NAVIGATOR && x.is_inline_vol_mode);
        let focused = st.global_focused.clone();
        let browser_edit = st.global_browser_edit_mode;
        let inst = st.instances.get_mut(ctx)?;
        let (preview_uri, new_focus) = render_data_uri_for_instance(
            inst,
            status.as_ref(),
            is_connected,
            &focused,
            browser_edit,
            any_nav_editing,
        );
        let obj = json!({
            "context": inst.context,
            "action": inst.action_uuid,
            "controller": inst.controller,
            "isConnected": is_connected,
            "isMasterMuted": status.as_ref().map(|s| s.is_master_muted).unwrap_or(false),
            "isEditing": inst.is_editing,
            "selectedIndex": inst.multi_meter_selected_index,
            "settings": inst.serialize_settings(),
            "groups": build_groups_json(status.as_ref()),
            "previewDataUri": preview_uri,
        });
        if let Some(f) = new_focus {
            st.global_focused = f;
        }
        Some(obj)
    }

    fn get_preview_png(&self, ctx: &str) -> Option<Vec<u8>> {
        let status = self.pipe.latest_status();
        let is_connected = self.pipe.is_connected();
        let mut st = self.state.lock().ok()?;
        let any_nav_editing = st.global_browser_edit_mode
            || st.instances.values().any(|x| x.action_uuid == ACTION_NAVIGATOR && x.is_inline_vol_mode);
        let focused = st.global_focused.clone();
        let browser_edit = st.global_browser_edit_mode;
        let inst = st.instances.get_mut(ctx)?;
        let (uri, _) = render_data_uri_for_instance(
            inst,
            status.as_ref(),
            is_connected,
            &focused,
            browser_edit,
            any_nav_editing,
        );
        const PREFIX: &str = "data:image/png;base64,";
        let b64 = uri.strip_prefix(PREFIX)?;
        BASE64.decode(b64).ok()
    }

    fn get_instances_json(&self) -> Value {
        let Ok(st) = self.state.lock() else {
            return json!({ "instances": [] });
        };
        let mut items: Vec<&ActionInstance> = st.instances.values().collect();
        items.sort_by_key(|i| {
            (
                if i.controller == "Knob" { 1 } else { 0 },
                if i.coord_row >= 0 { i.coord_row } else { 99 },
                if i.coord_col >= 0 { i.coord_col } else { 99 },
                i.action_uuid.as_str(),
            )
        });
        let arr: Vec<Value> = items
            .into_iter()
            .map(|inst| {
                let pos = if inst.coord_row >= 0 && inst.coord_col >= 0 {
                    format!("R{}·C{}", inst.coord_row + 1, inst.coord_col + 1)
                } else {
                    String::new()
                };
                json!({
                    "context": inst.context,
                    "action": inst.action_uuid,
                    "name": friendly_action_name(&inst.action_uuid),
                    "controller": inst.controller,
                    "position": pos,
                })
            })
            .collect();
        json!({ "instances": arr })
    }

    fn save_settings(&self, ctx: String, settings: Value, notify_pi: bool) -> BoxFut<Option<Value>> {
        let full_and_pi = self.state.lock().ok().and_then(|mut st| {
            let inst = st.instances.get_mut(&ctx)?;
            inst.apply_settings(Some(&settings));
            let full = inst.serialize_settings();
            let pi_uuid = if notify_pi {
                st.active_inspectors.get(&ctx).cloned()
            } else {
                None
            };
            Some((full, pi_uuid))
        });
        let Some((full, pi_uuid)) = full_and_pi else {
            return Box::pin(async { None });
        };

        self.persist_settings(&ctx, full.clone());
        if let Some(act_uuid) = pi_uuid {
            self.send_json(&json!({
                "event": "sendToPropertyInspector",
                "action": act_uuid,
                "context": ctx,
                "payload": { "settings": full },
            }));
        }
        self.render_instance_ctx(&ctx, true);
        let state_after = self.get_state_json(&ctx);
        Box::pin(async move { state_after })
    }

    fn simulate_action(&self, _ctx: String, _payload: Value) -> BoxFut<Option<Value>> {
        // Wired through `PluginApp::simulate_action_arc` via a separate wrapper if needed;
        // see `main.rs` which installs `ArcEditorBridge` so async gestures execute live!
        Box::pin(async { Some(json!({ "ok": false })) })
    }

    fn active_inspector_count(&self) -> usize {
        self.state.lock().map(|s| s.active_inspectors.len()).unwrap_or(0)
    }
}

pub fn install_full_editor_bridge(app: &Arc<PluginApp>) {
    struct Bridge(Arc<PluginApp>);

    impl EditorBackend for Bridge {
        fn get_state_json(&self, ctx: &str) -> Option<Value> {
            self.0.get_state_json(ctx)
        }
        fn get_preview_png(&self, ctx: &str) -> Option<Vec<u8>> {
            self.0.get_preview_png(ctx)
        }
        fn get_instances_json(&self) -> Value {
            self.0.get_instances_json()
        }
        fn save_settings(&self, ctx: String, settings: Value, notify_pi: bool) -> BoxFut<Option<Value>> {
            self.0.save_settings(ctx, settings, notify_pi)
        }
        fn simulate_action(&self, ctx: String, payload: Value) -> BoxFut<Option<Value>> {
            let app = Arc::clone(&self.0);
            Box::pin(async move {
                let uuid = app
                    .state
                    .lock()
                    .ok()
                    .and_then(|st| st.instances.get(&ctx).map(|i| i.action_uuid.clone()))?;
                let cmd = payload.get("command").and_then(Value::as_str).unwrap_or("");
                match cmd {
                    "scrollUp" => app.handle_dial_rotate(&ctx, -1).await,
                    "scrollDown" => app.handle_dial_rotate(&ctx, 1).await,
                    "click" if app.pipe.is_connected() => match uuid.as_str() {
                        ACTION_MULTIMETER_KEY => app.execute_multi_meter_key_click(&ctx).await,
                        ACTION_MULTIMETER_KNOB => app.execute_multi_meter_knob_click(&ctx).await,
                        ACTION_CAPTURE_ACTIVE => app.execute_capture_active_click(&ctx).await,
                        _ => app.handle_dial_up(&ctx).await,
                    },
                    "doubleClick" => {
                        let act = app.state.lock().ok().and_then(|st| {
                            let i = st.instances.get(&ctx)?;
                            if i.action_uuid == ACTION_MULTIMETER_KNOB {
                                Some((true, i.mm_double_click.clone()))
                            } else if i.action_uuid == ACTION_NAVIGATOR {
                                Some((false, i.nav_double_click.clone()))
                            } else {
                                None
                            }
                        });
                        if let Some((is_mm, g)) = act {
                            app.dispatch_gesture(&ctx, &g, "double", is_mm).await;
                        }
                    }
                    "tripleClick" => {
                        let act = app.state.lock().ok().and_then(|st| {
                            let i = st.instances.get(&ctx)?;
                            if i.action_uuid == ACTION_MULTIMETER_KNOB {
                                Some((true, i.mm_triple_click.clone()))
                            } else if i.action_uuid == ACTION_NAVIGATOR {
                                Some((false, i.nav_triple_click.clone()))
                            } else {
                                None
                            }
                        });
                        if let Some((is_mm, g)) = act {
                            app.dispatch_gesture(&ctx, &g, "triple", is_mm).await;
                        }
                    }
                    _ => {}
                }
                app.get_state_json(&ctx)
            })
        }
        fn active_inspector_count(&self) -> usize {
            self.0.active_inspector_count()
        }
    }

    let srv = Arc::new(FullEditorServer::new(Arc::new(Bridge(Arc::clone(app)))));
    if let Ok(mut slot) = app.editor_server.lock() {
        *slot = Some(srv);
    }
}

fn toggle_cmd(item_type: &str, id: &str, name: &str) -> Value {
    if item_type == "group" {
        json!({ "action": "toggleGroupMute", "groupId": id, "groupName": name })
    } else {
        json!({ "action": "toggleSourceMute", "sourceId": id, "sourceName": name })
    }
}

fn vol_cmd(item_type: &str, id: &str, name: &str, delta: f32) -> Option<Value> {
    if id.is_empty() && name.is_empty() {
        return None;
    }
    Some(if item_type == "group" {
        json!({ "action": "setGroupVolume", "groupId": id, "groupName": name, "delta": delta })
    } else {
        json!({ "action": "setSourceVolume", "sourceId": id, "sourceName": name, "delta": delta })
    })
}

fn get_meter_level(raw_peak: f32, precomputed_meter: f32) -> f32 {
    if precomputed_meter >= 0.0 {
        precomputed_meter.clamp(0.0, 1.0)
    } else {
        amplitude_to_meter_level(raw_peak)
    }
}

fn resolve_targets(refs: &[crate::models::SelectedItemRef], status: Option<&AppStatus>) -> Vec<SelectorItem> {
    let Some(status) = status else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for ct in refs {
        if ct.item_type == "group" {
            if let Some(g) = status.groups.iter().find(|x| {
                (!ct.id.is_empty() && x.id.eq_ignore_ascii_case(&ct.id))
                    || (!ct.name.is_empty() && x.name.eq_ignore_ascii_case(&ct.name))
            }) {
                out.push(SelectorItem {
                    item_type: "group".into(),
                    id: g.id.clone(),
                    name: g.name.clone(),
                    volume_percent: g.volume_percent,
                    is_muted: g.is_muted,
                    meter_level: get_meter_level(g.peak, g.peak_meter),
                });
            }
        } else {
            let found = status
                .groups
                .iter()
                .flat_map(|g| g.sources.iter())
                .find(|x| !ct.id.is_empty() && x.id.eq_ignore_ascii_case(&ct.id))
                .or_else(|| {
                    if ct.name.is_empty() {
                        None
                    } else {
                        status
                            .groups
                            .iter()
                            .flat_map(|g| g.sources.iter())
                            .find(|x| x.name.eq_ignore_ascii_case(&ct.name))
                    }
                });
            if let Some(s) = found {
                out.push(SelectorItem {
                    item_type: "source".into(),
                    id: s.id.clone(),
                    name: s.name.clone(),
                    volume_percent: s.volume_percent,
                    is_muted: s.is_muted,
                    meter_level: get_meter_level(s.peak, s.peak_meter),
                });
            }
        }
    }
    out
}

fn get_multi_meter_items(inst: &mut ActionInstance, status: Option<&AppStatus>) -> Vec<SelectorItem> {
    let Some(status) = status else {
        return Vec::new();
    };
    if inst.mm_in_subfolder {
        let sub_opt = status.groups.iter().find(|g| {
            !inst.mm_subfolder_group_id.is_empty()
                && g.id.eq_ignore_ascii_case(&inst.mm_subfolder_group_id)
        });
        if let Some(sub) = sub_opt {
            if !sub.sources.is_empty() {
                return sub
                    .sources
                    .iter()
                    .map(|s| SelectorItem {
                        item_type: "source".into(),
                        id: s.id.clone(),
                        name: s.name.clone(),
                        volume_percent: s.volume_percent,
                        is_muted: s.is_muted,
                        meter_level: get_meter_level(s.peak, s.peak_meter),
                    })
                    .collect();
            }
        }
        inst.mm_in_subfolder = false;
        inst.mm_subfolder_group_id.clear();
        inst.mm_subfolder_group_name.clear();
    }

    if !inst.selected_items.is_empty() {
        return resolve_targets(&inst.selected_items, Some(status));
    }

    if inst.has_initialized_filter {
        if inst.selected_group_ids.is_empty() && inst.selected_source_ids.is_empty() {
            return Vec::new();
        }
        let mut out = Vec::new();
        for g in &status.groups {
            if inst.selected_group_ids.contains(&g.id.to_ascii_lowercase()) {
                out.push(SelectorItem {
                    item_type: "group".into(),
                    id: g.id.clone(),
                    name: g.name.clone(),
                    volume_percent: g.volume_percent,
                    is_muted: g.is_muted,
                    meter_level: get_meter_level(g.peak, g.peak_meter),
                });
            }
            for s in &g.sources {
                if inst.selected_source_ids.contains(&s.id.to_ascii_lowercase()) {
                    out.push(SelectorItem {
                        item_type: "source".into(),
                        id: s.id.clone(),
                        name: s.name.clone(),
                        volume_percent: s.volume_percent,
                        is_muted: s.is_muted,
                        meter_level: get_meter_level(s.peak, s.peak_meter),
                    });
                }
            }
        }
        return out;
    }

    status
        .groups
        .iter()
        .map(|g| SelectorItem {
            item_type: "group".into(),
            id: g.id.clone(),
            name: g.name.clone(),
            volume_percent: g.volume_percent,
            is_muted: g.is_muted,
            meter_level: get_meter_level(g.peak, g.peak_meter),
        })
        .collect()
}

fn get_selector_items(inst: &ActionInstance, status: Option<&AppStatus>) -> Vec<SelectorItem> {
    let Some(status) = status else {
        return Vec::new();
    };
    let has_sel = !inst.selected_group_ids.is_empty() || !inst.selected_source_ids.is_empty();
    if inst.has_initialized_filter && !has_sel {
        return Vec::new();
    }
    let mut out = Vec::new();
    for g in &status.groups {
        if !has_sel || inst.selected_group_ids.contains(&g.id.to_ascii_lowercase()) {
            out.push(SelectorItem {
                item_type: "group".into(),
                id: g.id.clone(),
                name: g.name.clone(),
                volume_percent: g.volume_percent,
                is_muted: g.is_muted,
                meter_level: get_meter_level(g.peak, g.peak_meter),
            });
        }
        for s in &g.sources {
            if !has_sel || inst.selected_source_ids.contains(&s.id.to_ascii_lowercase()) {
                out.push(SelectorItem {
                    item_type: "source".into(),
                    id: s.id.clone(),
                    name: s.name.clone(),
                    volume_percent: s.volume_percent,
                    is_muted: s.is_muted,
                    meter_level: get_meter_level(s.peak, s.peak_meter),
                });
            }
        }
    }
    out
}

fn get_filtered_groups<'a>(inst: &ActionInstance, status: Option<&'a AppStatus>) -> Vec<&'a GroupDto> {
    let Some(status) = status else {
        return Vec::new();
    };
    if !inst.selected_group_ids.is_empty() {
        return status
            .groups
            .iter()
            .filter(|g| inst.selected_group_ids.contains(&g.id.to_ascii_lowercase()))
            .collect();
    }
    if inst.has_initialized_filter {
        return Vec::new();
    }
    status.groups.iter().collect()
}

fn get_filtered_sources_for_group<'a>(inst: &ActionInstance, group: &'a GroupDto) -> Vec<&'a SourceDto> {
    if !inst.selected_source_ids.is_empty() {
        return group
            .sources
            .iter()
            .filter(|s| inst.selected_source_ids.contains(&s.id.to_ascii_lowercase()))
            .collect();
    }
    if inst.has_initialized_filter {
        return Vec::new();
    }
    group.sources.iter().collect()
}

fn get_all_filtered_sources_flat<'a>(inst: &ActionInstance, status: Option<&'a AppStatus>) -> Vec<(&'a SourceDto, &'a str)> {
    let Some(status) = status else {
        return Vec::new();
    };
    let groups: Vec<&GroupDto> = if inst.nav_mode == "sources"
        || (inst.action_uuid == ACTION_SELECTOR && inst.selector_mode == "sources")
    {
        status.groups.iter().collect()
    } else {
        get_filtered_groups(inst, Some(status))
    };
    let mut out = Vec::new();
    for g in groups {
        for s in get_filtered_sources_for_group(inst, g) {
            out.push((s, g.name.as_str()));
        }
    }
    out
}

fn step_navigator_selection(inst: &mut ActionInstance, status: Option<&AppStatus>, ticks: i32) -> Option<FocusedItem> {
    match inst.nav_mode.as_str() {
        "tree" if !inst.in_group => {
            let groups = get_filtered_groups(inst, status);
            if groups.is_empty() {
                return None;
            }
            let idx = positive_mod(inst.root_group_index + ticks, groups.len());
            inst.root_group_index = idx as i32;
            Some(FocusedItem {
                item_type: "group".into(),
                id: groups[idx].id.clone(),
                name: groups[idx].name.clone(),
                group_name: String::new(),
            })
        }
        "tree" => {
            let g = status?.groups.iter().find(|x| x.id == inst.current_group_id)?;
            let sources = get_filtered_sources_for_group(inst, g);
            if sources.is_empty() {
                return None;
            }
            let idx = positive_mod(inst.child_source_index + ticks, sources.len());
            inst.child_source_index = idx as i32;
            Some(FocusedItem {
                item_type: "source".into(),
                id: sources[idx].id.clone(),
                name: sources[idx].name.clone(),
                group_name: g.name.clone(),
            })
        }
        "groups" => {
            let groups = get_filtered_groups(inst, status);
            if groups.is_empty() {
                return None;
            }
            let idx = positive_mod(inst.root_group_index + ticks, groups.len());
            inst.root_group_index = idx as i32;
            Some(FocusedItem {
                item_type: "group".into(),
                id: groups[idx].id.clone(),
                name: groups[idx].name.clone(),
                group_name: String::new(),
            })
        }
        "sources" => {
            let flat = get_all_filtered_sources_flat(inst, status);
            if flat.is_empty() {
                return None;
            }
            let idx = positive_mod(inst.flat_source_index + ticks, flat.len());
            inst.flat_source_index = idx as i32;
            Some(FocusedItem {
                item_type: "source".into(),
                id: flat[idx].0.id.clone(),
                name: flat[idx].0.name.clone(),
                group_name: flat[idx].1.to_string(),
            })
        }
        _ => None,
    }
}

fn build_groups_json(status: Option<&AppStatus>) -> Value {
    let Some(status) = status else {
        return json!([]);
    };
    let arr: Vec<Value> = status
        .groups
        .iter()
        .map(|g| {
            let srcs: Vec<Value> = g
                .sources
                .iter()
                .map(|s| {
                    json!({
                        "id": s.id,
                        "name": s.name,
                        "volumePercent": s.volume_percent,
                        "isMuted": s.is_muted,
                        "peakMeter": get_meter_level(s.peak, s.peak_meter),
                        "peakDb": s.peak_db,
                    })
                })
                .collect();
            json!({
                "id": g.id,
                "name": g.name,
                "volumePercent": g.volume_percent,
                "isMuted": g.is_muted,
                "peakMeter": get_meter_level(g.peak, g.peak_meter),
                "peakDb": g.peak_db,
                "sources": srcs,
            })
        })
        .collect();
    Value::Array(arr)
}

fn resolve_focused_display<'a>(
    focused: &FocusedItem,
    status: Option<&'a AppStatus>,
    fallback_sub: &str,
) -> (String, String, i32, bool, f32) {
    if !focused.id.is_empty() {
        if focused.item_type == "group" {
            let g = status.and_then(|s| s.groups.iter().find(|x| x.id == focused.id));
            return (
                g.map(|x| x.name.clone()).unwrap_or_else(|| focused.name.clone()),
                "GROUP".to_string(),
                g.map(|x| x.volume_percent).unwrap_or(100),
                g.map(|x| x.is_muted).unwrap_or(false),
                g.map(|x| get_meter_level(x.peak, x.peak_meter)).unwrap_or(0.0),
            );
        } else {
            let mut found = None;
            let mut gname = focused.group_name.clone();
            if let Some(s) = status {
                for grp in &s.groups {
                    if let Some(m) = grp.sources.iter().find(|x| x.id == focused.id) {
                        found = Some(m);
                        gname = grp.name.clone();
                        break;
                    }
                }
            }
            return (
                found.map(|x| x.name.clone()).unwrap_or_else(|| focused.name.clone()),
                if gname.is_empty() { "SOURCE".to_string() } else { gname },
                found.map(|x| x.volume_percent).unwrap_or(100),
                found.map(|x| x.is_muted).unwrap_or(false),
                found.map(|x| get_meter_level(x.peak, x.peak_meter)).unwrap_or(0.0),
            );
        }
    }
    let f = status.and_then(|s| s.focused_source.as_ref());
    (
        f.map(|x| x.name.clone()).unwrap_or_else(|| "No Focus".to_string()),
        fallback_sub.to_string(),
        f.map(|x| x.volume_percent).unwrap_or(100),
        f.map(|x| x.is_muted).unwrap_or(false),
        f.map(|x| get_meter_level(x.peak, x.peak_meter)).unwrap_or(0.0),
    )
}

fn render_data_uri_for_instance(
    inst: &mut ActionInstance,
    status: Option<&AppStatus>,
    is_connected: bool,
    focused: &FocusedItem,
    browser_edit: bool,
    any_nav_editing: bool,
) -> (String, Option<FocusedItem>) {
    match inst.action_uuid.as_str() {
        ACTION_GROUP => {
            let g = status.and_then(|s| {
                s.groups
                    .iter()
                    .find(|x| {
                        (!inst.target_group_id.is_empty() && x.id == inst.target_group_id)
                            || (!inst.target_group_name.is_empty()
                                && x.name.eq_ignore_ascii_case(&inst.target_group_name))
                    })
                    .or_else(|| s.groups.first())
            });
            let uri = render_knob(
                g.map(|x| x.name.as_str()).unwrap_or("Audio Group"),
                "GROUP",
                g.map(|x| x.volume_percent).unwrap_or(100),
                g.map(|x| x.is_muted).unwrap_or(false),
                g.map(|x| get_meter_level(x.peak, x.peak_meter)).unwrap_or(0.0),
                is_connected,
                "GROUP",
                false,
                "",
            );
            (uri, None)
        }
        ACTION_SOURCE => {
            let mut found = None;
            let mut gname = "GROUP".to_string();
            if let Some(s) = status {
                for g in &s.groups {
                    if let Some(m) = g.sources.iter().find(|x| {
                        (!inst.target_source_id.is_empty() && x.id == inst.target_source_id)
                            || (!inst.target_source_name.is_empty()
                                && x.name.eq_ignore_ascii_case(&inst.target_source_name))
                    }) {
                        found = Some(m);
                        gname = g.name.clone();
                        break;
                    }
                }
            }
            let title = found
                .map(|x| x.name.as_str())
                .unwrap_or(if inst.target_source_name.is_empty() {
                    "Select Source"
                } else {
                    inst.target_source_name.as_str()
                });
            let uri = render_knob(
                title,
                &gname,
                found.map(|x| x.volume_percent).unwrap_or(100),
                found.map(|x| x.is_muted).unwrap_or(false),
                found.map(|x| get_meter_level(x.peak, x.peak_meter)).unwrap_or(0.0),
                is_connected,
                "SOURCE",
                false,
                "",
            );
            (uri, None)
        }
        ACTION_NAVIGATOR => {
            if inst.is_inline_vol_mode || browser_edit {
                let (title, sub, vol, muted, meter) = resolve_focused_display(focused, status, "FOCUSED");
                let badge = if browser_edit && !inst.is_inline_vol_mode {
                    "EDITING".to_string()
                } else if inst.nav_vol_timeout_seconds > 0 {
                    format!("VOL ({}s)", inst.edit_remaining_seconds)
                } else {
                    "VOL & MUTE".to_string()
                };
                let hint = if browser_edit && !inst.is_inline_vol_mode {
                    "Turn: Vol | Click: Mute"
                } else if inst.entered_inline_via == "single" {
                    "Turn: Vol | Click: Back"
                } else {
                    "Turn: Vol | 1× Mute | Exit: Repeat"
                };
                let uri = render_knob(&title, &sub, vol, muted, meter, is_connected, &badge, true, hint);
                return (uri, None);
            }

            if inst.nav_mode == "tree" {
                if !inst.in_group {
                    let groups = get_filtered_groups(inst, status);
                    if groups.is_empty() {
                        return (render_terminal_tree_knob("root/", &[], 0, None, is_connected, "[Empty]"), None);
                    }
                    let idx = positive_mod(inst.root_group_index, groups.len());
                    inst.root_group_index = idx as i32;
                    let g = groups[idx];
                    let nf = FocusedItem {
                        item_type: "group".into(),
                        id: g.id.clone(),
                        name: g.name.clone(),
                        group_name: String::new(),
                    };
                    let names: Vec<String> = groups.iter().map(|x| format!("{}/", x.name)).collect();
                    let muted: Vec<bool> = groups.iter().map(|x| x.is_muted).collect();
                    return (
                        render_terminal_tree_knob("root/", &names, idx, Some(&muted), is_connected, ""),
                        Some(nf),
                    );
                } else {
                    let grp = status.and_then(|s| s.groups.iter().find(|g| g.id == inst.current_group_id));
                    let Some(g) = grp else {
                        inst.in_group = false;
                        return (render_terminal_tree_knob("root/", &[], 0, None, is_connected, ""), None);
                    };
                    let sources = get_filtered_sources_for_group(inst, g);
                    if sources.is_empty() {
                        return (render_terminal_tree_knob(&format!("{}/", g.name), &[], 0, None, is_connected, ""), None);
                    }
                    let idx = positive_mod(inst.child_source_index, sources.len());
                    inst.child_source_index = idx as i32;
                    let s = sources[idx];
                    let nf = FocusedItem {
                        item_type: "source".into(),
                        id: s.id.clone(),
                        name: s.name.clone(),
                        group_name: g.name.clone(),
                    };
                    let names: Vec<String> = sources.iter().map(|x| x.name.clone()).collect();
                    let muted: Vec<bool> = sources.iter().map(|x| x.is_muted).collect();
                    return (
                        render_terminal_tree_knob(&format!("{}/", g.name), &names, idx, Some(&muted), is_connected, ""),
                        Some(nf),
                    );
                }
            } else if inst.nav_mode == "groups" {
                let groups = get_filtered_groups(inst, status);
                if groups.is_empty() {
                    return (render_terminal_tree_knob("groups/", &[], 0, None, is_connected, ""), None);
                }
                let idx = positive_mod(inst.root_group_index, groups.len());
                inst.root_group_index = idx as i32;
                let g = groups[idx];
                let nf = FocusedItem {
                    item_type: "group".into(),
                    id: g.id.clone(),
                    name: g.name.clone(),
                    group_name: String::new(),
                };
                let names: Vec<String> = groups.iter().map(|x| x.name.clone()).collect();
                let muted: Vec<bool> = groups.iter().map(|x| x.is_muted).collect();
                return (
                    render_terminal_tree_knob("groups/", &names, idx, Some(&muted), is_connected, ""),
                    Some(nf),
                );
            } else {
                let flat = get_all_filtered_sources_flat(inst, status);
                if flat.is_empty() {
                    return (render_terminal_tree_knob("sources/", &[], 0, None, is_connected, ""), None);
                }
                let idx = positive_mod(inst.flat_source_index, flat.len());
                inst.flat_source_index = idx as i32;
                let (s, gname) = flat[idx];
                let nf = FocusedItem {
                    item_type: "source".into(),
                    id: s.id.clone(),
                    name: s.name.clone(),
                    group_name: gname.to_string(),
                };
                let names: Vec<String> = flat.iter().map(|(x, _)| x.name.clone()).collect();
                let muted: Vec<bool> = flat.iter().map(|(x, _)| x.is_muted).collect();
                return (
                    render_terminal_tree_knob("sources/", &names, idx, Some(&muted), is_connected, ""),
                    Some(nf),
                );
            }
        }
        ACTION_COMPANION => {
            let (title, sub, vol, muted, meter) = resolve_focused_display(focused, status, "COMPANION");
            let uri = if inst.controller == "Keypad" {
                let tick = volume_percent_to_meter_ceiling(vol, status.map(|s| s.volume_curve.as_str()));
                render_companion_keypad(&title, &sub, vol, tick, muted, meter, is_connected, any_nav_editing)
            } else {
                render_knob(
                    &title,
                    &sub,
                    vol,
                    muted,
                    meter,
                    is_connected,
                    if any_nav_editing { "EDITING" } else { "COMPANION" },
                    any_nav_editing,
                    "",
                )
            };
            (uri, None)
        }
        ACTION_SELECTOR => {
            let items = get_selector_items(inst, status);
            let flat: Vec<FlatListItem> = items
                .into_iter()
                .map(|it| FlatListItem {
                    name: it.name,
                    volume_percent: it.volume_percent,
                    is_muted: it.is_muted,
                })
                .collect();
            let sel = if flat.is_empty() {
                0
            } else {
                positive_mod(inst.selector_index, flat.len())
            };
            (
                render_flat_list_knob(&flat, sel, is_connected, inst.is_editing, inst.edit_remaining_seconds),
                None,
            )
        }
        ACTION_MUTETOGGLE => {
            let items = get_selector_items(inst, status);
            let (title, sub, vol, muted) = if items.is_empty() {
                (
                    if inst.custom_title.is_empty() { "Mute Toggle".to_string() } else { inst.custom_title.clone() },
                    "(No Items)".to_string(),
                    100,
                    false,
                )
            } else if items.len() == 1 {
                let it = &items[0];
                (
                    if inst.custom_title.is_empty() { it.name.clone() } else { inst.custom_title.clone() },
                    if it.item_type == "group" { "GROUP" } else { "SOURCE" }.to_string(),
                    it.volume_percent,
                    it.is_muted,
                )
            } else {
                (
                    if inst.custom_title.is_empty() { "MULTI MUTE".to_string() } else { inst.custom_title.clone() },
                    format!("{} ITEMS", items.len()),
                    100,
                    items.iter().all(|it| it.is_muted),
                )
            };
            let uri = if inst.controller == "Knob" {
                render_knob(&title, &sub, vol, muted, 0.0, is_connected, "MUTE", false, "")
            } else {
                render_keypad(&title, &sub, vol, muted, is_connected)
            };
            (uri, None)
        }
        ACTION_MASTER => {
            let is_muted = status
                .map(|s| s.is_master_muted)
                .unwrap_or(false);
            (render_keypad("MASTER", "ALL GROUPS", 100, is_muted, is_connected), None)
        }
        ACTION_MULTIMETER_KEY | ACTION_MULTIMETER_KNOB => {
            let is_knob = inst.action_uuid == ACTION_MULTIMETER_KNOB;
            let curve = status.map(|s| s.volume_curve.as_str());
            let raw_items = get_multi_meter_items(inst, status);
            let render_items: Vec<MultiMeterItem> = raw_items
                .iter()
                .map(|it| MultiMeterItem {
                    name: it.name.clone(),
                    volume_percent: it.volume_percent,
                    volume_tick_position: volume_percent_to_meter_ceiling(it.volume_percent, curve),
                    is_muted: it.is_muted,
                    meter_level: it.meter_level,
                })
                .collect();

            let all_muted_visual = if is_knob {
                false
            } else if inst.key_click_behavior == "muteMaster" {
                status.map(|s| s.is_master_muted).unwrap_or(false)
            } else if inst.key_click_behavior == "muteSpecific" && !inst.click_targets.is_empty() {
                let resolved = resolve_targets(&inst.click_targets, status);
                !resolved.is_empty() && resolved.iter().all(|x| x.is_muted)
            } else {
                !render_items.is_empty() && render_items.iter().all(|x| x.is_muted)
            };

            let sel = if render_items.is_empty() {
                0
            } else {
                positive_mod(inst.multi_meter_selected_index, render_items.len())
            };
            let opts = MultiMeterOptions {
                is_knob,
                orientation: inst.orientation.clone(),
                layout_mode: inst.layout_mode.clone(),
                text_align: inst.text_align.clone(),
                label_truncate_mode: inst.label_truncate_mode.clone(),
                label_font_scale: inst.label_font_scale,
                show_volume_percent: inst.show_volume_percent,
                volume_percent_position: inst.volume_percent_position.clone(),
                volume_percent_font_scale: inst.volume_percent_font_scale,
                show_volume_tick: inst.show_volume_tick,
                selected_index: sel,
                is_editing: is_knob && inst.is_editing,
                edit_remaining_seconds: inst.edit_remaining_seconds,
                all_muted_visual,
                subfolder_header: if is_knob && inst.mm_in_subfolder {
                    inst.mm_subfolder_group_name.clone()
                } else {
                    String::new()
                },
            };
            (render_multi_meter(&render_items, &opts, is_connected), None)
        }
        ACTION_CAPTURE_ACTIVE => {
            let mut grp_name = inst.target_group_name.clone();
            if let Some(s) = status {
                let target_grp = s
                    .groups
                    .iter()
                    .find(|g| {
                        (!inst.target_group_id.is_empty()
                            && g.id.eq_ignore_ascii_case(&inst.target_group_id))
                            || (!inst.target_group_name.is_empty()
                                && g.name.eq_ignore_ascii_case(&inst.target_group_name))
                    })
                    .or_else(|| {
                        s.groups
                            .iter()
                            .find(|g| g.name.to_ascii_lowercase().contains("game"))
                    })
                    .or_else(|| s.groups.first());
                if let Some(g) = target_grp {
                    grp_name = g.name.clone();
                }
            }

            if !inst.capture_flash_state.is_empty()
                && inst.capture_flash_until.map(|t| Instant::now() < t).unwrap_or(false)
            {
                let pill = match inst.capture_flash_state.as_str() {
                    "added" => "ADDED",
                    "removed" => "REMOVED",
                    _ => "SKIPPED",
                };
                return (
                    render_capture_active_keypad(&grp_name, &inst.capture_flash_title, pill, &inst.capture_flash_state, 0.0, is_connected),
                    None,
                );
            }

            if inst.capture_mode == "latchToggle"
                && (!inst.capture_latched_source_id.is_empty()
                    || !inst.capture_latched_process_name.is_empty())
            {
                let mut live = None;
                if let Some(s) = status {
                    for g in &s.groups {
                        if let Some(m) = g.sources.iter().find(|src| {
                            (!inst.capture_latched_source_id.is_empty()
                                && src.id.eq_ignore_ascii_case(&inst.capture_latched_source_id))
                                || (!inst.capture_latched_process_name.is_empty()
                                    && src.name.eq_ignore_ascii_case(&inst.capture_latched_process_name))
                        }) {
                            live = Some(m);
                            grp_name = g.name.clone();
                            break;
                        }
                    }
                }
                if let Some(src) = live {
                    inst.capture_latched_at = None;
                    let meter = get_meter_level(src.peak, src.peak_meter);
                    return (
                        render_capture_active_keypad(&grp_name, &src.name, "STOP", "live", meter, is_connected),
                        None,
                    );
                } else if inst
                    .capture_latched_at
                    .map(|t| t.elapsed() < Duration::from_millis(2500))
                    .unwrap_or(false)
                {
                    let pending_name = if inst.capture_latched_process_name.is_empty() {
                        "CAPTURING"
                    } else {
                        inst.capture_latched_process_name.as_str()
                    };
                    return (
                        render_capture_active_keypad(&grp_name, pending_name, "STOP", "live", 0.0, is_connected),
                        None,
                    );
                } else if status.is_some() {
                    inst.capture_latched_source_id.clear();
                    inst.capture_latched_process_name.clear();
                    inst.capture_latched_group_id.clear();
                    inst.capture_latched_at = None;
                }
            }

            let (idle_title, idle_pill) = if inst.capture_mode == "latchToggle" {
                ("CAPTURE", "LATCH")
            } else {
                ("ADD / REM", "FOCUS")
            };
            (
                render_capture_active_keypad(&grp_name, idle_title, idle_pill, "idle", 0.0, is_connected),
                None,
            )
        }
        _ => (String::new(), None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latch_toggle_survives_stale_status_during_grace_window() {
        let mut inst = ActionInstance::new(
            "ctx_cap".into(),
            ACTION_CAPTURE_ACTIVE.into(),
            "Keypad".into(),
            0,
            0,
        );
        inst.capture_mode = "latchToggle".into();
        inst.capture_latched_source_id = "new-src-1".into();
        inst.capture_latched_process_name = "Antigravity IDE".into();
        inst.capture_latched_group_id = "grp-games".into();
        inst.capture_latched_at = Some(Instant::now());

        let stale_status = AppStatus {
            groups: vec![GroupDto {
                id: "grp-games".into(),
                name: "Games".into(),
                sources: vec![], // brand-new source not in stale 50ms snapshot yet
                ..Default::default()
            }],
            ..Default::default()
        };

        let (uri, _) = render_data_uri_for_instance(
            &mut inst,
            Some(&stale_status),
            true,
            &FocusedItem::default(),
            false,
            false,
        );
        assert!(uri.starts_with("data:image/png;base64,"));
        // Must NOT wipe latched fields during the grace window!
        assert_eq!(inst.capture_latched_source_id, "new-src-1");
        assert_eq!(inst.capture_latched_process_name, "Antigravity IDE");
        assert!(inst.capture_latched_at.is_some());

        // Once the source actually appears in status, grace timestamp clears and latch stays active.
        let fresh_status = AppStatus {
            groups: vec![GroupDto {
                id: "grp-games".into(),
                name: "Games".into(),
                sources: vec![SourceDto {
                    id: "new-src-1".into(),
                    name: "Antigravity IDE".into(),
                    ..Default::default()
                }],
                ..Default::default()
            }],
            ..Default::default()
        };
        render_data_uri_for_instance(
            &mut inst,
            Some(&fresh_status),
            true,
            &FocusedItem::default(),
            false,
            false,
        );
        assert_eq!(inst.capture_latched_source_id, "new-src-1");
        assert!(inst.capture_latched_at.is_none());

        // If the source disappears after confirmation (deleted manually), latch auto-resets.
        render_data_uri_for_instance(
            &mut inst,
            Some(&stale_status),
            true,
            &FocusedItem::default(),
            false,
            false,
        );
        assert!(inst.capture_latched_source_id.is_empty());
        assert!(inst.capture_latched_process_name.is_empty());
    }
}
