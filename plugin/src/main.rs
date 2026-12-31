#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod editor_server;
mod models;
mod pipe;
mod renderer;
mod text_shape;
mod win32;

use tokio::sync::mpsc;

use crate::app::{install_full_editor_bridge, PluginApp};

#[tokio::main]
async fn main() {
    let args: Vec<String> = std::env::args().collect();
    let mut port: u16 = 0;
    let mut plugin_uuid = String::new();
    let mut register_event = "registerPlugin".to_string();

    let mut i = 1;
    while i < args.len() {
        let flag = args[i].as_str();
        if flag.eq_ignore_ascii_case("-port") && i + 1 < args.len() {
            port = args[i + 1].parse::<u16>().unwrap_or(0);
            i += 2;
        } else if flag.eq_ignore_ascii_case("-pluginUUID") && i + 1 < args.len() {
            plugin_uuid = args[i + 1].clone();
            i += 2;
        } else if flag.eq_ignore_ascii_case("-registerEvent") && i + 1 < args.len() {
            register_event = args[i + 1].clone();
            i += 2;
        } else {
            i += 1;
        }
    }

    if port == 0 || plugin_uuid.is_empty() {
        eprintln!("WeWillVBAN Plugin - Stream Deck & StreamDock integration");
        eprintln!("Usage: WeWillVbanPlugin -port <port> -pluginUUID <uuid> -registerEvent <event>");
        return;
    }

    let (ws_tx, ws_rx) = mpsc::unbounded_channel::<String>();
    let app = PluginApp::new(ws_tx);
    install_full_editor_bridge(&app);

    if let Err(err) = app.run_with_rx(port, &plugin_uuid, &register_event, ws_rx).await {
        editor_server::debug_log(&format!("Plugin loop terminated with error: {err}"));
    }
}
