use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, RwLock};
use std::time::Duration;

use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::sync::{mpsc, Notify};

use crate::models::{AppStatus, CaptureResultDto};

pub const PIPE_FULL_PATH: &str = r"\\.\pipe\WeWillVBAN_IPC";

pub enum PipeEvent {
    Status(AppStatus),
    CaptureResult(CaptureResultDto),
    ConnectionChanged,
}

pub struct NamedPipeClient {
    connected: Arc<AtomicBool>,
    latest_status: Arc<RwLock<Option<AppStatus>>>,
    wake_signal: Arc<Notify>,
    shutdown: Arc<Notify>,
    write_tx: Arc<RwLock<Option<mpsc::Sender<Vec<u8>>>>>,
}

impl NamedPipeClient {
    pub fn new() -> Self {
        Self {
            connected: Arc::new(AtomicBool::new(false)),
            latest_status: Arc::new(RwLock::new(None)),
            wake_signal: Arc::new(Notify::new()),
            shutdown: Arc::new(Notify::new()),
            write_tx: Arc::new(RwLock::new(None)),
        }
    }

    pub fn is_connected(&self) -> bool {
        self.connected.load(Ordering::Relaxed)
    }

    pub fn latest_status(&self) -> Option<AppStatus> {
        self.latest_status.read().ok().and_then(|g| g.clone())
    }

    pub fn wake_up(&self) {
        self.wake_signal.notify_one();
    }

    pub fn shutdown(&self) {
        self.shutdown.notify_waiters();
    }

    pub fn start(&self, event_tx: mpsc::UnboundedSender<PipeEvent>) {
        let connected = Arc::clone(&self.connected);
        let latest_status = Arc::clone(&self.latest_status);
        let wake_signal = Arc::clone(&self.wake_signal);
        let shutdown = Arc::clone(&self.shutdown);
        let write_tx_slot = Arc::clone(&self.write_tx);

        tokio::spawn(async move {
            loop {
                #[cfg(windows)]
                {
                    use tokio::net::windows::named_pipe::ClientOptions;

                    match ClientOptions::new().open(PIPE_FULL_PATH) {
                        Ok(pipe) => {
                            connected.store(true, Ordering::Relaxed);
                            let _ = event_tx.send(PipeEvent::ConnectionChanged);

                            let (read_half, mut write_half) = tokio::io::split(pipe);
                            let (out_tx, mut out_rx) = mpsc::channel::<Vec<u8>>(64);
                            if let Ok(mut slot) = write_tx_slot.write() {
                                *slot = Some(out_tx);
                            }

                            let writer_shutdown = Arc::clone(&shutdown);
                            let writer_task = tokio::spawn(async move {
                                loop {
                                    tokio::select! {
                                        _ = writer_shutdown.notified() => break,
                                        msg = out_rx.recv() => {
                                            match msg {
                                                Some(bytes) => {
                                                    if write_half.write_all(&bytes).await.is_err()
                                                        || write_half.flush().await.is_err()
                                                    {
                                                        break;
                                                    }
                                                }
                                                None => break,
                                            }
                                        }
                                    }
                                }
                            });

                            let mut reader = BufReader::new(read_half);
                            let mut line = String::new();
                            loop {
                                line.clear();
                                tokio::select! {
                                    _ = shutdown.notified() => break,
                                    res = reader.read_line(&mut line) => {
                                        match res {
                                            Ok(0) | Err(_) => break,
                                            Ok(_) => {
                                                let trimmed = line.trim();
                                                if trimmed.is_empty() {
                                                    continue;
                                                }
                                                if let Ok(val) = serde_json::from_str::<Value>(trimmed) {
                                                    match val.get("type").and_then(Value::as_str).unwrap_or("") {
                                                        "status" => {
                                                            if let Ok(status) = serde_json::from_value::<AppStatus>(val) {
                                                                if let Ok(mut guard) = latest_status.write() {
                                                                    *guard = Some(status.clone());
                                                                }
                                                                let _ = event_tx.send(PipeEvent::Status(status));
                                                            }
                                                        }
                                                        "captureResult" => {
                                                            if let Ok(res_dto) = serde_json::from_value::<CaptureResultDto>(val) {
                                                                let _ = event_tx.send(PipeEvent::CaptureResult(res_dto));
                                                            }
                                                        }
                                                        _ => {}
                                                    }
                                                }
                                            }
                                        }
                                    }
                                }
                            }

                            if let Ok(mut slot) = write_tx_slot.write() {
                                *slot = None;
                            }
                            writer_task.abort();
                            connected.store(false, Ordering::Relaxed);
                            let _ = event_tx.send(PipeEvent::ConnectionChanged);
                        }
                        Err(_) => {
                            connected.store(false, Ordering::Relaxed);
                        }
                    }
                }

                #[cfg(not(windows))]
                {
                    let _ = &event_tx;
                    let _ = &latest_status;
                    let _ = &write_tx_slot;
                }

                tokio::select! {
                    _ = shutdown.notified() => break,
                    _ = wake_signal.notified() => {}
                    _ = tokio::time::sleep(Duration::from_millis(1000)) => {}
                }
            }
        });
    }

    pub async fn send_command(&self, command: &Value) -> bool {
        if !self.is_connected() {
            return false;
        }
        let sender = match self.write_tx.read() {
            Ok(g) => g.clone(),
            Err(_) => return false,
        };
        let Some(tx) = sender else {
            return false;
        };
        let Ok(mut line) = serde_json::to_string(command) else {
            return false;
        };
        line.push('\n');
        tokio::time::timeout(Duration::from_millis(200), tx.send(line.into_bytes()))
            .await
            .map(|r| r.is_ok())
            .unwrap_or(false)
    }
}
