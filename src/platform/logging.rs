use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::config::config_folder;

/// Maximum log file size before rotating to `.old` (1 MB).
pub const MAX_LOG_BYTES: u64 = 1024 * 1024;
/// Retention period for rotated `.old` log files.
pub const OLD_LOG_RETENTION_DAYS: u64 = 7;
/// Duplicate consecutive message suppression window.
pub const DUPLICATE_WINDOW_SECS: f64 = 2.0;

struct LogState {
    log_path: PathBuf,
    old_path: PathBuf,
    last_message: String,
    last_time: Option<Instant>,
    suppressed_duplicates: u32,
}

impl LogState {
    fn new(log_path: PathBuf) -> Self {
        let mut old_os = log_path.as_os_str().to_os_string();
        old_os.push(".old");
        Self {
            log_path,
            old_path: PathBuf::from(old_os),
            last_message: String::new(),
            last_time: None,
            suppressed_duplicates: 0,
        }
    }

    fn write(&mut self, message: &str, now: Instant) {
        if let Some(dir) = self.log_path.parent() {
            if !dir.as_os_str().is_empty() {
                let _ = fs::create_dir_all(dir);
            }
        }

        if message == self.last_message {
            if let Some(prev) = self.last_time {
                if now.duration_since(prev).as_secs_f64() < DUPLICATE_WINDOW_SECS {
                    self.suppressed_duplicates += 1;
                    return;
                }
            }
        }

        rotate_or_cleanup_log(&self.log_path, &self.old_path);

        let Ok(mut file) = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.log_path)
        else {
            return;
        };

        let ts = format_timestamp();
        if self.suppressed_duplicates > 0 {
            let _ = writeln!(
                file,
                "[{ts}] [LogGuard] Suppressed {} duplicate log entries.",
                self.suppressed_duplicates
            );
            self.suppressed_duplicates = 0;
        }

        self.last_message = message.to_string();
        self.last_time = Some(now);
        let _ = writeln!(file, "[{ts}] {message}");
    }
}

/// Testable rotating/deduplicating logger instance.
pub struct LogGuard {
    state: Mutex<LogState>,
}

impl LogGuard {
    pub fn new(log_path: PathBuf) -> Self {
        Self {
            state: Mutex::new(LogState::new(log_path)),
        }
    }

    pub fn log(&self, message: &str) {
        self.log_at(message, Instant::now());
    }

    pub fn log_at(&self, message: &str, now: Instant) {
        if let Ok(mut guard) = self.state.lock() {
            guard.write(message, now);
        }
    }
}

/// Rotates `log_path` to `old_path` if size >= 1 MB and removes `old_path` if older than 7 days.
pub fn rotate_or_cleanup_log(log_path: &Path, old_path: &Path) {
    if old_path.exists() {
        if let Ok(meta) = fs::metadata(old_path) {
            if let Ok(modified) = meta.modified() {
                if let Ok(age) = SystemTime::now().duration_since(modified) {
                    if age > Duration::from_secs(OLD_LOG_RETENTION_DAYS * 86_400) {
                        let _ = fs::remove_file(old_path);
                    }
                }
            }
        }
    }

    if let Ok(meta) = fs::metadata(log_path) {
        if meta.len() >= MAX_LOG_BYTES {
            let _ = fs::remove_file(old_path);
            let _ = fs::rename(log_path, old_path);
        }
    }
}

fn global_logger() -> &'static LogGuard {
    static LOGGER: OnceLock<LogGuard> = OnceLock::new();
    LOGGER.get_or_init(|| {
        let log_path = config_folder().join("startup.log");
        LogGuard::new(log_path)
    })
}

/// Appends a message to `%APPDATA%\WeWillVBAN\startup.log` with rotation and 2s deduplication.
pub fn log_message(message: &str) {
    global_logger().log(message);
}

fn format_timestamp() -> String {
    let dur = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default();
    let total_secs = dur.as_secs();
    let millis = dur.subsec_millis();
    let secs_of_day = total_secs % 86_400;
    let h = secs_of_day / 3600;
    let m = (secs_of_day % 3600) / 60;
    let s = secs_of_day % 60;
    format!("{total_secs} {h:02}:{m:02}:{s:02}.{millis:03}")
}
