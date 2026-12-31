use std::collections::HashSet;
use std::sync::atomic::{AtomicBool, AtomicI64};
use std::sync::Arc;
use std::time::Instant;

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use tokio::sync::Notify;

pub const ACTION_GROUP: &str = "com.wewill.vban.group";
pub const ACTION_SOURCE: &str = "com.wewill.vban.source";
pub const ACTION_NAVIGATOR: &str = "com.wewill.vban.navigator";
pub const ACTION_COMPANION: &str = "com.wewill.vban.companion";
pub const ACTION_SELECTOR: &str = "com.wewill.vban.selector";
pub const ACTION_MUTETOGGLE: &str = "com.wewill.vban.mutetoggle";
pub const ACTION_MASTER: &str = "com.wewill.vban.master";
pub const ACTION_MULTIMETER_KEY: &str = "com.wewill.vban.multimeter.key";
pub const ACTION_MULTIMETER_KNOB: &str = "com.wewill.vban.multimeter.knob";
pub const ACTION_CAPTURE_ACTIVE: &str = "com.wewill.vban.captureactive";

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SourceDto {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default = "default_one_f32")]
    pub volume: f32,
    #[serde(default = "default_hundred_i32")]
    pub volume_percent: i32,
    #[serde(default)]
    pub is_muted: bool,
    #[serde(default)]
    pub peak: f32,
    #[serde(default = "default_neg_one_f32")]
    pub peak_meter: f32,
    #[serde(default = "default_neg_60_f32")]
    pub peak_db: f32,
    #[serde(default)]
    pub status: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GroupDto {
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default = "default_one_f32")]
    pub master_volume: f32,
    #[serde(default = "default_hundred_i32")]
    pub volume_percent: i32,
    #[serde(default)]
    pub is_muted: bool,
    #[serde(default)]
    pub peak: f32,
    #[serde(default = "default_neg_one_f32")]
    pub peak_meter: f32,
    #[serde(default = "default_neg_60_f32")]
    pub peak_db: f32,
    #[serde(default)]
    pub rms: f32,
    #[serde(default)]
    pub target_ip: String,
    #[serde(default)]
    pub target_port: i32,
    #[serde(default)]
    pub stream_name: String,
    #[serde(default)]
    pub sources: Vec<SourceDto>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AppStatus {
    #[serde(rename = "type", default = "default_status_type")]
    pub msg_type: String,
    #[serde(default = "default_app_name")]
    pub app: String,
    #[serde(default = "default_version")]
    pub version: String,
    #[serde(default = "default_curve")]
    pub volume_curve: String,
    #[serde(default)]
    pub focused_index: i32,
    #[serde(default)]
    pub focused_source: Option<SourceDto>,
    #[serde(default)]
    pub is_master_muted: bool,
    #[serde(default)]
    pub groups: Vec<GroupDto>,
}

impl Default for AppStatus {
    fn default() -> Self {
        Self {
            msg_type: default_status_type(),
            app: default_app_name(),
            version: default_version(),
            volume_curve: default_curve(),
            focused_index: 0,
            focused_source: None,
            is_master_muted: false,
            groups: Vec::new(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CaptureResultDto {
    #[serde(rename = "type", default)]
    pub msg_type: String,
    #[serde(default)]
    pub success: bool,
    #[serde(default)]
    pub op: String,
    #[serde(default)]
    pub context: String,
    #[serde(default)]
    pub group_id: String,
    #[serde(default)]
    pub group_name: String,
    #[serde(default)]
    pub source_id: String,
    #[serde(default)]
    pub process_name: String,
    #[serde(default)]
    pub error: String,
}

fn default_one_f32() -> f32 {
    1.0
}
fn default_hundred_i32() -> i32 {
    100
}
fn default_neg_one_f32() -> f32 {
    -1.0
}
fn default_neg_60_f32() -> f32 {
    -60.0
}
fn default_status_type() -> String {
    "status".to_string()
}
fn default_app_name() -> String {
    "WeWillVBAN".to_string()
}
fn default_version() -> String {
    "1.0.0".to_string()
}
fn default_curve() -> String {
    "Quadratic".to_string()
}

#[derive(Debug, Clone)]
pub struct FocusedItem {
    pub item_type: String, // "group" | "source"
    pub id: String,
    pub name: String,
    pub group_name: String,
}

impl Default for FocusedItem {
    fn default() -> Self {
        Self {
            item_type: "group".to_string(),
            id: String::new(),
            name: String::new(),
            group_name: String::new(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SelectedItemRef {
    pub item_type: String, // "group" | "source"
    pub id: String,
    pub name: String,
}

#[derive(Debug, Clone)]
pub struct SelectorItem {
    pub item_type: String, // "group" | "source"
    pub id: String,
    pub name: String,
    pub volume_percent: i32,
    pub is_muted: bool,
    pub meter_level: f32,
}

#[derive(Debug)]
pub struct ActionInstance {
    pub context: String,
    pub action_uuid: String,
    pub target_group_id: String,
    pub target_group_name: String,
    pub target_source_id: String,
    pub target_source_name: String,
    pub volume_step: i32,
    pub dial_down_time: Option<Instant>,
    pub last_dial_up_time: Option<Instant>,
    pub last_rendered_uri: String,

    // Navigator Mode: "tree", "groups", "sources"
    pub nav_mode: String,
    pub in_group: bool,
    pub current_group_id: String,
    pub root_group_index: i32,
    pub child_source_index: i32,
    pub flat_source_index: i32,
    pub has_initialized_filter: bool,
    pub selected_group_ids: HashSet<String>, // stored lowercased for case-insensitive matching
    pub selected_source_ids: HashSet<String>,

    // Selector Action
    pub selector_mode: String, // "sources" | "groups"
    pub edit_timeout_seconds: i32,
    pub is_editing: bool,
    pub edit_remaining_seconds: i32,
    pub selector_index: i32,
    pub timeout_generation: u64,
    pub timeout_cancel: Option<Arc<Notify>>,
    pub custom_title: String,
    pub controller: String, // "Keypad" | "Knob"
    pub coord_row: i32,
    pub coord_col: i32,

    // Multi Volume Meter (Key & Knob)
    pub selected_items: Vec<SelectedItemRef>,
    pub orientation: String,         // "horizontal" | "vertical"
    pub layout_mode: String,         // "auto" | "spacious" | "compact"
    pub text_align: String,          // "left" | "center" | "right"
    pub label_truncate_mode: String, // "firstChar"|"threeDot"|"fourDot"|"fourCut"
    pub label_font_scale: i32,       // 75..=160
    pub show_volume_percent: bool,
    pub volume_percent_position: String, // "opposite"|"left"|"right"|"beforeName"|"afterName"|"barRight"
    pub volume_percent_font_scale: i32,  // 70..=160
    pub show_volume_tick: bool,
    pub key_click_behavior: String, // "muteSelected" | "muteSpecific" | "muteMaster"
    pub click_targets: Vec<SelectedItemRef>,
    pub enable_double_click_edit: bool,
    pub multi_meter_selected_index: i32,

    // Navigator Gesture Mapping & Inline Volume Mode
    pub nav_single_click: String,
    pub nav_double_click: String,
    pub nav_triple_click: String,
    pub nav_scroll_action: String, // "navigate" | "volume" | "none"
    pub nav_vol_timeout_seconds: i32,
    pub is_inline_vol_mode: bool,
    pub entered_inline_via: String,
    pub pending_click_count: u32,
    pub multi_click_gen: u64,
    pub multi_click_cancel: Option<Arc<Notify>>,

    // Multi Meter Knob Gesture Mapping & Subfolder navigation
    pub mm_single_click: String,
    pub mm_double_click: String,
    pub mm_triple_click: String,
    pub mm_scroll_action: String, // "navigate" | "volume" | "none"
    pub empty_folder_action: String,   // "none" | "edit" | "mute"
    pub source_fallback_action: String, // "none" | "edit" | "mute"
    pub mm_in_subfolder: bool,
    pub mm_subfolder_group_id: String,
    pub mm_subfolder_group_name: String,
    pub mm_subfolder_saved_index: i32,

    // Companion Keypad Behavior
    pub companion_key_behavior: String, // "toggleMute"|"toggleBrowserEdit"|"displayOnly"

    // Capture Active Window Audio
    pub capture_mode: String, // "focusToggle" | "latchToggle"
    pub capture_latched_source_id: String,
    pub capture_latched_process_name: String,
    pub capture_latched_group_id: String,
    pub capture_latched_at: Option<Instant>,
    pub capture_flash_state: String, // "" | "added" | "removed" | "error"
    pub capture_flash_title: String,
    pub capture_flash_until: Option<Instant>,

    // Render coalescing & throttling
    pub render_in_flight: Arc<AtomicBool>,
    pub render_dirty: Arc<AtomicBool>,
    pub last_meter_render_ms: Arc<AtomicI64>,
}

impl ActionInstance {
    pub fn new(context: String, action_uuid: String, controller: String, row: i32, col: i32) -> Self {
        Self {
            context,
            action_uuid,
            target_group_id: String::new(),
            target_group_name: String::new(),
            target_source_id: String::new(),
            target_source_name: String::new(),
            volume_step: 2,
            dial_down_time: None,
            last_dial_up_time: None,
            last_rendered_uri: String::new(),

            nav_mode: "tree".to_string(),
            in_group: false,
            current_group_id: String::new(),
            root_group_index: 0,
            child_source_index: 0,
            flat_source_index: 0,
            has_initialized_filter: false,
            selected_group_ids: HashSet::new(),
            selected_source_ids: HashSet::new(),

            selector_mode: "sources".to_string(),
            edit_timeout_seconds: 5,
            is_editing: false,
            edit_remaining_seconds: 5,
            selector_index: 0,
            timeout_generation: 0,
            timeout_cancel: None,
            custom_title: String::new(),
            controller,
            coord_row: row,
            coord_col: col,

            selected_items: Vec::new(),
            orientation: "horizontal".to_string(),
            layout_mode: "auto".to_string(),
            text_align: "left".to_string(),
            label_truncate_mode: "threeDot".to_string(),
            label_font_scale: 100,
            show_volume_percent: false,
            volume_percent_position: "opposite".to_string(),
            volume_percent_font_scale: 100,
            show_volume_tick: true,
            key_click_behavior: "muteSelected".to_string(),
            click_targets: Vec::new(),
            enable_double_click_edit: true,
            multi_meter_selected_index: 0,

            nav_single_click: "enterExit".to_string(),
            nav_double_click: "openVolumeOverlay".to_string(),
            nav_triple_click: "none".to_string(),
            nav_scroll_action: "navigate".to_string(),
            nav_vol_timeout_seconds: 0,
            is_inline_vol_mode: false,
            entered_inline_via: String::new(),
            pending_click_count: 0,
            multi_click_gen: 0,
            multi_click_cancel: None,

            mm_single_click: "toggleMute".to_string(),
            mm_double_click: "toggleEdit".to_string(),
            mm_triple_click: "none".to_string(),
            mm_scroll_action: "navigate".to_string(),
            empty_folder_action: "none".to_string(),
            source_fallback_action: "none".to_string(),
            mm_in_subfolder: false,
            mm_subfolder_group_id: String::new(),
            mm_subfolder_group_name: String::new(),
            mm_subfolder_saved_index: 0,

            companion_key_behavior: "toggleMute".to_string(),

            capture_mode: "focusToggle".to_string(),
            capture_latched_source_id: String::new(),
            capture_latched_process_name: String::new(),
            capture_latched_group_id: String::new(),
            capture_latched_at: None,
            capture_flash_state: String::new(),
            capture_flash_title: String::new(),
            capture_flash_until: None,

            render_in_flight: Arc::new(AtomicBool::new(false)),
            render_dirty: Arc::new(AtomicBool::new(false)),
            last_meter_render_ms: Arc::new(AtomicI64::new(0)),
        }
    }

    pub fn cancel_timers(&mut self) {
        if let Some(n) = self.timeout_cancel.take() {
            n.notify_waiters();
        }
        self.timeout_generation = self.timeout_generation.wrapping_add(1);
        if let Some(n) = self.multi_click_cancel.take() {
            n.notify_waiters();
        }
        self.multi_click_gen = self.multi_click_gen.wrapping_add(1);
        self.pending_click_count = 0;
    }

    pub fn apply_settings(&mut self, s: Option<&Value>) {
        let Some(obj) = s.and_then(Value::as_object) else {
            return;
        };

        if let Some(v) = get_str(obj, "groupId") {
            self.target_group_id = v;
        }
        if let Some(v) = get_str(obj, "groupName") {
            self.target_group_name = v;
        }
        if let Some(v) = get_str(obj, "sourceId") {
            self.target_source_id = v;
        }
        if let Some(v) = get_str(obj, "sourceName") {
            self.target_source_name = v;
        }
        if let Some(v) = get_i32(obj, "volumeStep") {
            self.volume_step = v;
        }
        if let Some(v) = get_str(obj, "navMode") {
            self.nav_mode = v;
        }
        if let Some(v) = get_str(obj, "selectorMode") {
            self.selector_mode = v;
        }
        if let Some(v) = get_i32(obj, "editTimeout") {
            self.edit_timeout_seconds = v;
        }
        if let Some(v) = get_str(obj, "customTitle") {
            self.custom_title = v;
        }
        if let Some(v) = get_bool(obj, "hasInitializedFilter") {
            self.has_initialized_filter = v;
        }

        if let Some(arr) = obj.get("selectedGroups").and_then(Value::as_array) {
            self.selected_group_ids = arr
                .iter()
                .filter_map(Value::as_str)
                .filter(|x| !x.is_empty())
                .map(|x| x.to_ascii_lowercase())
                .collect();
        }
        if let Some(arr) = obj.get("selectedSources").and_then(Value::as_array) {
            self.selected_source_ids = arr
                .iter()
                .filter_map(Value::as_str)
                .filter(|x| !x.is_empty())
                .map(|x| x.to_ascii_lowercase())
                .collect();
        }

        if let Some(arr) = obj.get("selectedItems").and_then(Value::as_array) {
            self.selected_items = parse_item_refs(arr);
        }

        if let Some(v) = get_str(obj, "orientation") {
            self.orientation = v;
        }
        if let Some(v) = get_str(obj, "layoutMode") {
            self.layout_mode = v;
        }
        if let Some(v) = get_str(obj, "textAlign") {
            self.text_align = v;
        }
        if let Some(v) = get_str(obj, "labelTruncateMode") {
            self.label_truncate_mode = v;
        }
        if let Some(v) = get_i32(obj, "labelFontScale") {
            self.label_font_scale = v.clamp(75, 160);
        }
        if let Some(v) = get_bool(obj, "showVolumePercent") {
            self.show_volume_percent = v;
        }
        if let Some(v) = get_str(obj, "volumePercentPosition") {
            self.volume_percent_position = v;
        }
        if let Some(v) = get_i32(obj, "volumePercentFontScale") {
            self.volume_percent_font_scale = v.clamp(70, 160);
        }
        if let Some(v) = get_bool(obj, "showVolumeTick") {
            self.show_volume_tick = v;
        }
        if let Some(v) = get_str(obj, "keyClickBehavior") {
            self.key_click_behavior = v;
        }

        if let Some(arr) = obj.get("clickTargets").and_then(Value::as_array) {
            self.click_targets = parse_item_refs(arr);
        } else if let Some(id) = get_str(obj, "clickTargetId") {
            if !id.is_empty() {
                // Backward compatibility for single-target settings saved before multi-target update
                self.click_targets = vec![SelectedItemRef {
                    item_type: get_str(obj, "clickTargetType").unwrap_or_else(|| "source".into()),
                    id,
                    name: get_str(obj, "clickTargetName").unwrap_or_default(),
                }];
            }
        }

        if let Some(v) = get_bool(obj, "enableDoubleClickEdit") {
            self.enable_double_click_edit = v;
        }

        if let Some(v) = get_str(obj, "navSingleClick") {
            self.nav_single_click = v;
        }
        if let Some(v) = get_str(obj, "navDoubleClick") {
            self.nav_double_click = v;
        }
        if let Some(v) = get_str(obj, "navTripleClick") {
            self.nav_triple_click = v;
        }
        if let Some(v) = get_str(obj, "navScrollAction") {
            self.nav_scroll_action = v;
        }
        if let Some(v) = get_i32(obj, "navVolTimeout") {
            self.nav_vol_timeout_seconds = v;
        }
        if let Some(v) = get_str(obj, "companionKeyBehavior") {
            self.companion_key_behavior = v;
        }

        if let Some(v) = get_str(obj, "mmSingleClick") {
            self.mm_single_click = v;
        }
        if let Some(v) = get_str(obj, "mmDoubleClick") {
            self.mm_double_click = v;
        } else if let Some(enabled) = get_bool(obj, "enableDoubleClickEdit") {
            self.mm_double_click = if enabled { "toggleEdit" } else { "none" }.to_string();
        }
        if let Some(v) = get_str(obj, "mmTripleClick") {
            self.mm_triple_click = v;
        }
        if let Some(v) = get_str(obj, "mmScrollAction") {
            self.mm_scroll_action = v;
        }
        if let Some(v) = get_str(obj, "emptyFolderAction") {
            self.empty_folder_action = v;
        }
        if let Some(v) = get_str(obj, "sourceFallbackAction") {
            self.source_fallback_action = v;
        }
        if let Some(v) = get_str(obj, "captureMode") {
            self.capture_mode = v;
        }
        if let Some(v) = get_str(obj, "captureLatchedSourceId") {
            self.capture_latched_source_id = v;
        }
        if let Some(v) = get_str(obj, "captureLatchedProcessName") {
            self.capture_latched_process_name = v;
        }
        if let Some(v) = get_str(obj, "captureLatchedGroupId") {
            self.capture_latched_group_id = v;
        }
    }

    pub fn serialize_settings(&self) -> Value {
        let mut g_arr: Vec<String> = self.selected_group_ids.iter().cloned().collect();
        g_arr.sort();
        let mut s_arr: Vec<String> = self.selected_source_ids.iter().cloned().collect();
        s_arr.sort();

        let si_arr: Vec<Value> = self
            .selected_items
            .iter()
            .map(|it| {
                json!({
                    "type": it.item_type,
                    "id": it.id,
                    "name": it.name,
                })
            })
            .collect();

        let ct_arr: Vec<Value> = self
            .click_targets
            .iter()
            .map(|ct| {
                json!({
                    "type": ct.item_type,
                    "id": ct.id,
                    "name": ct.name,
                })
            })
            .collect();

        json!({
            "groupId": self.target_group_id,
            "groupName": self.target_group_name,
            "sourceId": self.target_source_id,
            "sourceName": self.target_source_name,
            "volumeStep": self.volume_step,
            "navMode": self.nav_mode,
            "selectorMode": self.selector_mode,
            "editTimeout": self.edit_timeout_seconds,
            "customTitle": self.custom_title,
            "hasInitializedFilter": self.has_initialized_filter,
            "selectedGroups": g_arr,
            "selectedSources": s_arr,
            "selectedItems": si_arr,
            "orientation": self.orientation,
            "layoutMode": self.layout_mode,
            "textAlign": self.text_align,
            "labelTruncateMode": self.label_truncate_mode,
            "labelFontScale": self.label_font_scale,
            "showVolumePercent": self.show_volume_percent,
            "volumePercentPosition": self.volume_percent_position,
            "volumePercentFontScale": self.volume_percent_font_scale,
            "showVolumeTick": self.show_volume_tick,
            "keyClickBehavior": self.key_click_behavior,
            "clickTargets": ct_arr,
            "enableDoubleClickEdit": self.enable_double_click_edit,
            "navSingleClick": self.nav_single_click,
            "navDoubleClick": self.nav_double_click,
            "navTripleClick": self.nav_triple_click,
            "navScrollAction": self.nav_scroll_action,
            "navVolTimeout": self.nav_vol_timeout_seconds,
            "companionKeyBehavior": self.companion_key_behavior,
            "mmSingleClick": self.mm_single_click,
            "mmDoubleClick": self.mm_double_click,
            "mmTripleClick": self.mm_triple_click,
            "mmScrollAction": self.mm_scroll_action,
            "emptyFolderAction": self.empty_folder_action,
            "sourceFallbackAction": self.source_fallback_action,
            "captureMode": self.capture_mode,
            "captureLatchedSourceId": self.capture_latched_source_id,
            "captureLatchedProcessName": self.capture_latched_process_name,
            "captureLatchedGroupId": self.capture_latched_group_id,
        })
    }
}

pub fn positive_mod(val: i32, m: usize) -> usize {
    if m == 0 {
        return 0;
    }
    let mi = m as i32;
    let r = val % mi;
    (if r < 0 { r + mi } else { r }) as usize
}

pub fn friendly_action_name(uuid: &str) -> &'static str {
    match uuid {
        ACTION_MULTIMETER_KEY | ACTION_MULTIMETER_KNOB => "Multi Meter",
        ACTION_NAVIGATOR => "Navigator (1)",
        ACTION_COMPANION => "Companion (2)",
        ACTION_SELECTOR => "Smart Selector",
        ACTION_MUTETOGGLE => "Mute Toggle",
        ACTION_GROUP => "Mixer Group",
        ACTION_SOURCE => "Audio Source",
        ACTION_MASTER => "Master Mute",
        ACTION_CAPTURE_ACTIVE => "Capture App",
        _ => "Action",
    }
}

fn parse_item_refs(arr: &[Value]) -> Vec<SelectedItemRef> {
    let mut out = Vec::new();
    for n in arr {
        if let Some(obj) = n.as_object() {
            let id = get_str(obj, "id").unwrap_or_default();
            let item_type = get_str(obj, "type").unwrap_or_else(|| "source".into());
            let name = get_str(obj, "name").unwrap_or_default();
            if !id.is_empty() || !name.is_empty() {
                out.push(SelectedItemRef {
                    item_type,
                    id,
                    name,
                });
            }
        }
    }
    out
}

fn get_str(obj: &Map<String, Value>, key: &str) -> Option<String> {
    obj.get(key).and_then(|v| {
        if v.is_null() {
            None
        } else {
            v.as_str().map(ToOwned::to_owned)
        }
    })
}

fn get_i32(obj: &Map<String, Value>, key: &str) -> Option<i32> {
    obj.get(key).and_then(|v| {
        v.as_i64()
            .map(|n| n as i32)
            .or_else(|| v.as_f64().map(|n| n.round() as i32))
            .or_else(|| v.as_str().and_then(|s| s.parse::<i32>().ok()))
    })
}

fn get_bool(obj: &Map<String, Value>, key: &str) -> Option<bool> {
    obj.get(key).and_then(Value::as_bool)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn positive_mod_wraps_negatives() {
        assert_eq!(positive_mod(-1, 4), 3);
        assert_eq!(positive_mod(-5, 4), 3);
        assert_eq!(positive_mod(0, 4), 0);
        assert_eq!(positive_mod(5, 4), 1);
        assert_eq!(positive_mod(3, 0), 0);
    }

    #[test]
    fn settings_round_trip_and_backward_compat() {
        let mut inst = ActionInstance::new("ctx".into(), ACTION_MULTIMETER_KEY.into(), "Keypad".into(), 0, 1);
        let legacy = json!({
            "clickTargetId": "src-1",
            "clickTargetType": "source",
            "clickTargetName": "Spotify",
            "enableDoubleClickEdit": false,
            "labelFontScale": 250,
            "volumePercentFontScale": 40,
            "showVolumePercent": true,
            "volumePercentPosition": "barRight",
            "selectedGroups": ["GRP-1"]
        });
        inst.apply_settings(Some(&legacy));
        assert_eq!(inst.click_targets.len(), 1);
        assert_eq!(inst.click_targets[0].id, "src-1");
        assert_eq!(inst.mm_double_click, "none");
        assert_eq!(inst.label_font_scale, 160);
        assert_eq!(inst.volume_percent_font_scale, 70);
        assert!(inst.selected_group_ids.contains("grp-1"));

        let saved = inst.serialize_settings();
        let mut inst2 = ActionInstance::new("ctx2".into(), ACTION_MULTIMETER_KEY.into(), "Keypad".into(), 0, 1);
        inst2.apply_settings(Some(&saved));
        assert_eq!(inst2.click_targets, inst.click_targets);
        assert_eq!(inst2.show_volume_percent, true);
        assert_eq!(inst2.volume_percent_position, "barRight");
        assert_eq!(inst2.mm_double_click, "none");
    }
}
