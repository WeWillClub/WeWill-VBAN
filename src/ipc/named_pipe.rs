use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::Duration;

use serde::{Deserialize, Serialize};
use serde_json::Value;
use tokio::sync::{broadcast, Notify};

pub const PIPE_NAME: &str = "WeWillVBAN_IPC";
pub const PIPE_FULL_PATH: &str = r"\\.\pipe\WeWillVBAN_IPC";
/// 20 FPS real-time status & VU meter broadcast interval.
pub const IPC_BROADCAST_INTERVAL_MS: u64 = 50;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceStatusDto {
    pub id: String,
    pub name: String,
    pub volume: f32,
    pub volume_percent: i32,
    pub is_muted: bool,
    pub peak: f32,
    pub peak_meter: f32,
    pub peak_db: f32,
    pub status: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupStatusDto {
    pub id: String,
    pub name: String,
    pub master_volume: f32,
    pub volume_percent: i32,
    pub is_muted: bool,
    pub peak: f32,
    pub peak_meter: f32,
    pub peak_db: f32,
    pub rms: f32,
    pub target_ip: String,
    pub target_port: u16,
    pub stream_name: String,
    pub sources: Vec<SourceStatusDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppStatusDto {
    #[serde(rename = "type")]
    pub msg_type: String,
    pub app: String,
    pub version: String,
    pub volume_curve: String,
    pub is_master_muted: bool,
    pub focused_index: i32,
    pub focused_source: Option<SourceStatusDto>,
    pub groups: Vec<GroupStatusDto>,
}

impl AppStatusDto {
    pub fn empty(version: impl Into<String>, volume_curve: impl Into<String>) -> Self {
        Self {
            msg_type: "status".to_string(),
            app: "WeWillVBAN".to_string(),
            version: version.into(),
            volume_curve: volume_curve.into(),
            is_master_muted: false,
            focused_index: 0,
            focused_source: None,
            groups: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureResultDto {
    #[serde(rename = "type")]
    pub msg_type: String,
    pub success: bool,
    pub op: String,
    pub context: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub group_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub process_name: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
}

impl CaptureResultDto {
    pub fn ok(
        op: impl Into<String>,
        context: String,
        group_id: String,
        group_name: String,
        source_id: String,
        process_name: String,
    ) -> Self {
        Self {
            msg_type: "captureResult".to_string(),
            success: true,
            op: op.into(),
            context,
            group_id: Some(group_id),
            group_name: Some(group_name),
            source_id: Some(source_id),
            process_name: Some(process_name),
            error: None,
        }
    }

    pub fn err(context: String, error: impl Into<String>) -> Self {
        Self {
            msg_type: "captureResult".to_string(),
            success: false,
            op: "error".to_string(),
            context,
            group_id: None,
            group_name: None,
            source_id: None,
            process_name: None,
            error: Some(error.into()),
        }
    }
}

/// Host callbacks implemented by the application state coordinator (Phase 3 / GUI).
pub trait IpcHost: Send + Sync + 'static {
    fn get_status(&self) -> AppStatusDto;
    fn show_window(&self);
    fn toggle_group_mute(&self, group_id: &str, group_name: &str) -> bool;
    fn set_group_volume(
        &self,
        group_id: &str,
        group_name: &str,
        absolute: Option<f32>,
        delta: Option<f32>,
    ) -> bool;
    fn toggle_source_mute(&self, source_id: &str, source_name: &str) -> bool;
    fn set_source_volume(
        &self,
        source_id: &str,
        source_name: &str,
        absolute: Option<f32>,
        delta: Option<f32>,
    ) -> bool;
    fn cycle_focus(&self, delta: i32);
    fn toggle_focused_mute(&self);
    fn adjust_focused_volume(&self, delta: f32);
    fn toggle_master_mute(&self);
    fn add_process_source(
        &self,
        group_id: &str,
        group_name: &str,
        process_name: &str,
        process_id: u32,
        context: String,
    ) -> CaptureResultDto;
    fn remove_source(
        &self,
        group_id: &str,
        source_id: &str,
        process_name: &str,
        context: String,
    ) -> CaptureResultDto;
    fn toggle_process_source(
        &self,
        group_id: &str,
        group_name: &str,
        process_name: &str,
        process_id: u32,
        context: String,
    ) -> CaptureResultDto;
}

/// Windows Named Pipe IPC server (`\\.\pipe\WeWillVBAN_IPC`).
///
/// Mirrors `WeWillVBAN.SystemIntegration.NamedPipeIpcServer`:
/// - Newline-delimited UTF-8 JSON framing.
/// - 20 FPS status push broadcast to all connected clients.
/// - `showwindow` always succeeds even when integration is disabled.
pub struct NamedPipeIpcServer {
    host: Arc<dyn IpcHost>,
    is_enabled: Arc<AtomicBool>,
    shutdown: Arc<Notify>,
    broadcast_tx: broadcast::Sender<Arc<String>>,
}

impl NamedPipeIpcServer {
    pub fn new(host: Arc<dyn IpcHost>) -> Self {
        Self::with_enabled_flag(host, Arc::new(AtomicBool::new(true)))
    }

    pub fn with_enabled_flag(host: Arc<dyn IpcHost>, is_enabled: Arc<AtomicBool>) -> Self {
        let (broadcast_tx, _) = broadcast::channel(16);
        Self {
            host,
            is_enabled,
            shutdown: Arc::new(Notify::new()),
            broadcast_tx,
        }
    }

    pub fn is_enabled(&self) -> bool {
        self.is_enabled.load(Ordering::Relaxed)
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.is_enabled.store(enabled, Ordering::Relaxed);
    }

    pub fn shutdown(&self) {
        self.shutdown.notify_waiters();
    }

    #[inline]
    pub fn connected_clients(&self) -> usize {
        self.broadcast_tx.receiver_count()
    }

    #[inline]
    pub fn has_clients(&self) -> bool {
        self.connected_clients() > 0
    }

    pub fn status_json(&self) -> String {
        serde_json::to_string(&self.host.get_status()).unwrap_or_else(|_| {
            r#"{"type":"actionResult","success":false,"error":"serialization error"}"#.to_string()
        })
    }

    /// Executes a single newline-free JSON command string and returns the JSON response string.
    pub fn execute_action(&self, json_body: &str) -> String {
        execute_action_with_host(self.host.as_ref(), self.is_enabled(), json_body)
    }

    /// Spawns the 20 FPS broadcast loop and named pipe accept loop onto the current Tokio runtime.
    pub fn start(&self) {
        let host = Arc::clone(&self.host);
        let is_enabled = Arc::clone(&self.is_enabled);
        let shutdown = Arc::clone(&self.shutdown);
        let tx = self.broadcast_tx.clone();

        tokio::spawn(async move {
            let mut ticker = tokio::time::interval(Duration::from_millis(IPC_BROADCAST_INTERVAL_MS));
            ticker.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            loop {
                tokio::select! {
                    _ = shutdown.notified() => break,
                    _ = ticker.tick() => {
                        if !is_enabled.load(Ordering::Relaxed) || tx.receiver_count() == 0 {
                            continue;
                        }
                        if let Ok(json) = serde_json::to_string(&host.get_status()) {
                            let _ = tx.send(Arc::new(json));
                        }
                    }
                }
            }
        });

        #[cfg(windows)]
        {
            let host = Arc::clone(&self.host);
            let is_enabled = Arc::clone(&self.is_enabled);
            let shutdown = Arc::clone(&self.shutdown);
            let tx = self.broadcast_tx.clone();

            tokio::spawn(async move {
                windows_accept_loop(host, is_enabled, shutdown, tx).await;
            });
        }
    }
}

/// Pure JSON command dispatcher used by both the Named Pipe loop and unit tests.
pub fn execute_action_with_host(host: &dyn IpcHost, is_enabled: bool, json_body: &str) -> String {
    let root: Value = match serde_json::from_str(json_body) {
        Ok(v) => v,
        Err(err) => {
            return serde_json::json!({
                "type": "actionResult",
                "success": false,
                "error": err.to_string(),
            })
            .to_string();
        }
    };

    let action = get_str(&root, "action").to_ascii_lowercase();

    // `showwindow` bypasses the `is_enabled` check for single-instance activation.
    if action == "showwindow" {
        host.show_window();
        return r#"{"type":"actionResult","success":true}"#.to_string();
    }

    if !is_enabled {
        return r#"{"type":"actionResult","success":false,"error":"Stream Deck integration is currently disabled in settings"}"#.to_string();
    }

    let status_json = |h: &dyn IpcHost| {
        serde_json::to_string(&h.get_status()).unwrap_or_else(|_| {
            r#"{"type":"actionResult","success":false,"error":"serialization error"}"#.to_string()
        })
    };

    match action.as_str() {
        "getstatus" => status_json(host),
        "togglegroupmute" => {
            let group_id = get_str(&root, "groupId");
            let group_name = get_str(&root, "groupName");
            if host.toggle_group_mute(&group_id, &group_name) {
                status_json(host)
            } else {
                unknown_target_response()
            }
        }
        "setgroupvolume" => {
            let group_id = get_str(&root, "groupId");
            let group_name = get_str(&root, "groupName");
            let abs = get_f32(&root, "volume");
            let delta = get_f32(&root, "delta");
            if host.set_group_volume(&group_id, &group_name, abs, delta) {
                status_json(host)
            } else {
                unknown_target_response()
            }
        }
        "togglesourcemute" => {
            let source_id = get_str(&root, "sourceId");
            let source_name = get_str(&root, "sourceName");
            if host.toggle_source_mute(&source_id, &source_name) {
                status_json(host)
            } else {
                unknown_target_response()
            }
        }
        "setsourcevolume" => {
            let source_id = get_str(&root, "sourceId");
            let source_name = get_str(&root, "sourceName");
            let abs = get_f32(&root, "volume");
            let delta = get_f32(&root, "delta");
            if host.set_source_volume(&source_id, &source_name, abs, delta) {
                status_json(host)
            } else {
                unknown_target_response()
            }
        }
        "cyclefocus" => {
            let delta = get_i32(&root, "delta").unwrap_or(1);
            host.cycle_focus(delta);
            status_json(host)
        }
        "togglefocusedmute" => {
            host.toggle_focused_mute();
            status_json(host)
        }
        "adjustfocusedvolume" => {
            let delta = get_f32(&root, "delta").unwrap_or(0.05);
            host.adjust_focused_volume(delta);
            status_json(host)
        }
        "mastermute" => {
            host.toggle_master_mute();
            status_json(host)
        }
        "addprocesssource" => {
            let group_id = get_str(&root, "groupId");
            let group_name = get_str(&root, "groupName");
            let proc_name = get_str(&root, "processName");
            let pid = get_u32(&root, "processId").unwrap_or(0);
            let context = get_str(&root, "context");
            let res = host.add_process_source(&group_id, &group_name, &proc_name, pid, context);
            serde_json::to_string(&res).unwrap_or_else(|_| unknown_target_response())
        }
        "removesource" => {
            let group_id = get_str(&root, "groupId");
            let source_id = get_str(&root, "sourceId");
            let proc_name = get_str(&root, "processName");
            let context = get_str(&root, "context");
            let res = host.remove_source(&group_id, &source_id, &proc_name, context);
            serde_json::to_string(&res).unwrap_or_else(|_| unknown_target_response())
        }
        "toggleprocesssource" => {
            let group_id = get_str(&root, "groupId");
            let group_name = get_str(&root, "groupName");
            let proc_name = get_str(&root, "processName");
            let pid = get_u32(&root, "processId").unwrap_or(0);
            let context = get_str(&root, "context");
            let res = host.toggle_process_source(&group_id, &group_name, &proc_name, pid, context);
            serde_json::to_string(&res).unwrap_or_else(|_| unknown_target_response())
        }
        _ => unknown_target_response(),
    }
}

fn unknown_target_response() -> String {
    r#"{"type":"actionResult","success":false,"error":"Unknown action or target not found"}"#
        .to_string()
}

fn get_str(root: &Value, key: &str) -> String {
    root.get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn get_f32(root: &Value, key: &str) -> Option<f32> {
    root.get(key).and_then(Value::as_f64).map(|v| v as f32)
}

fn get_i32(root: &Value, key: &str) -> Option<i32> {
    root.get(key).and_then(Value::as_i64).map(|v| v as i32)
}

fn get_u32(root: &Value, key: &str) -> Option<u32> {
    root.get(key).and_then(Value::as_u64).map(|v| v as u32)
}

#[cfg(windows)]
fn create_pipe_instance(is_first: bool) -> std::io::Result<tokio::net::windows::named_pipe::NamedPipeServer> {
    use tokio::net::windows::named_pipe::ServerOptions;
    use windows::core::PCWSTR;
    use windows::Win32::Foundation::LocalFree;
    use windows::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};

    // SDDL granting Generic All to Everyone (WorldSid) so elevated Stream Deck / StreamDock
    // processes can connect cleanly to \\.\pipe\WeWillVBAN_IPC.
    let sddl: Vec<u16> = "D:(A;;GA;;;WD)".encode_utf16().chain(Some(0)).collect();
    let mut sd = PSECURITY_DESCRIPTOR::default();

    let converted = unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR(sddl.as_ptr()),
            SDDL_REVISION_1,
            &mut sd,
            None,
        )
        .is_ok()
    };

    if converted && !sd.is_invalid() {
        let mut sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd.0,
            bInheritHandle: false.into(),
        };
        let res = unsafe {
            ServerOptions::new()
                .first_pipe_instance(is_first)
                .in_buffer_size(4096)
                .out_buffer_size(4096)
                .create_with_security_attributes_raw(
                    PIPE_FULL_PATH,
                    (&mut sa as *mut SECURITY_ATTRIBUTES).cast(),
                )
        };
        unsafe {
            let _ = LocalFree(windows::Win32::Foundation::HLOCAL(sd.0));
        }
        if res.is_ok() {
            return res;
        }
    }

    // Fallback to default DACL if SDDL conversion fails.
    ServerOptions::new()
        .first_pipe_instance(is_first)
        .in_buffer_size(4096)
        .out_buffer_size(4096)
        .create(PIPE_FULL_PATH)
}

#[cfg(windows)]
async fn windows_accept_loop(
    host: Arc<dyn IpcHost>,
    is_enabled: Arc<AtomicBool>,
    shutdown: Arc<Notify>,
    broadcast_tx: broadcast::Sender<Arc<String>>,
) {
    let mut is_first = true;
    loop {
        let server = match create_pipe_instance(is_first) {
            Ok(s) => s,
            Err(_) => {
                tokio::select! {
                    _ = shutdown.notified() => break,
                    _ = tokio::time::sleep(Duration::from_millis(250)) => continue,
                }
            }
        };
        is_first = false;

        tokio::select! {
            _ = shutdown.notified() => break,
            res = server.connect() => {
                if res.is_err() {
                    continue;
                }
            }
        }

        let client_host = Arc::clone(&host);
        let client_enabled = Arc::clone(&is_enabled);
        let client_shutdown = Arc::clone(&shutdown);
        let client_rx = broadcast_tx.subscribe();

        tokio::spawn(async move {
            handle_pipe_client(server, client_host, client_enabled, client_shutdown, client_rx)
                .await;
        });
    }
}

#[cfg(windows)]
async fn handle_pipe_client(
    pipe: tokio::net::windows::named_pipe::NamedPipeServer,
    host: Arc<dyn IpcHost>,
    is_enabled: Arc<AtomicBool>,
    shutdown: Arc<Notify>,
    mut broadcast_rx: broadcast::Receiver<Arc<String>>,
) {
    use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

    let (read_half, mut write_half) = tokio::io::split(pipe);
    let mut reader = BufReader::new(read_half);
    let mut line = String::new();

    // Send initial state immediately upon connection.
    if let Ok(initial) = serde_json::to_string(&host.get_status()) {
        let _ = write_half.write_all(initial.as_bytes()).await;
        let _ = write_half.write_all(b"\n").await;
        let _ = write_half.flush().await;
    }

    loop {
        line.clear();
        tokio::select! {
            _ = shutdown.notified() => break,
            read_res = reader.read_line(&mut line) => {
                match read_res {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        let trimmed = line.trim();
                        if !trimmed.is_empty() {
                            let resp = execute_action_with_host(
                                host.as_ref(),
                                is_enabled.load(Ordering::Relaxed),
                                trimmed,
                            );
                            // Push fresh status BEFORE captureResult so clients' latest_status
                            // already reflects the newly added/removed source when latching.
                            if resp.contains("\"type\":\"captureResult\"") {
                                if let Ok(fresh) = serde_json::to_string(&host.get_status()) {
                                    if write_half.write_all(fresh.as_bytes()).await.is_err()
                                        || write_half.write_all(b"\n").await.is_err()
                                        || write_half.flush().await.is_err()
                                    {
                                        break;
                                    }
                                }
                            }
                            if write_half.write_all(resp.as_bytes()).await.is_err()
                                || write_half.write_all(b"\n").await.is_err()
                                || write_half.flush().await.is_err()
                            {
                                break;
                            }
                        }
                    }
                }
            }
            msg = broadcast_rx.recv() => {
                match msg {
                    Ok(json) => {
                        if write_half.write_all(json.as_bytes()).await.is_err()
                            || write_half.write_all(b"\n").await.is_err()
                            || write_half.flush().await.is_err()
                        {
                            break;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => continue,
                    Err(broadcast::error::RecvError::Closed) => break,
                }
            }
        }
    }
}
