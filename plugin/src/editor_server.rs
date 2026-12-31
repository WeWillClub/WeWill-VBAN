use std::collections::HashMap;
use std::fs::{self, OpenOptions};
use std::future::Future;
use std::io::Write;
use std::net::SocketAddr;
use std::path::PathBuf;
use std::pin::Pin;
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Value};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::Notify;
use uuid::Uuid;

const IDLE_TIMEOUT: Duration = Duration::from_secs(5 * 60);
const MAX_LOG_BYTES: u64 = 1024 * 1024;
const MAX_HEADER_BYTES: usize = 65_536;
const MAX_BODY_BYTES: usize = 2 * 1024 * 1024;

pub type BoxFut<T> = Pin<Box<dyn Future<Output = T> + Send>>;

pub trait EditorBackend: Send + Sync + 'static {
    fn get_state_json(&self, ctx: &str) -> Option<Value>;
    fn get_preview_png(&self, ctx: &str) -> Option<Vec<u8>>;
    fn get_instances_json(&self) -> Value;
    fn save_settings(&self, ctx: String, settings: Value, notify_pi: bool) -> BoxFut<Option<Value>>;
    fn simulate_action(&self, ctx: String, payload: Value) -> BoxFut<Option<Value>>;
    fn active_inspector_count(&self) -> usize;
    fn touch_activity(&self) {}
}

fn debug_logging_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var("WEWILL_DEBUG").as_deref() == Ok("1"))
}

pub fn debug_log(message: &str) {
    if !debug_logging_enabled() {
        return;
    }
    static LOG_LOCK: OnceLock<Mutex<()>> = OnceLock::new();
    let _guard = LOG_LOCK.get_or_init(|| Mutex::new(())).lock();

    let Some(appdata) = std::env::var_os("APPDATA") else {
        return;
    };
    let dir = PathBuf::from(appdata).join("WeWillVBAN");
    let _ = fs::create_dir_all(&dir);
    let file = dir.join("editor_debug.log");
    if let Ok(meta) = fs::metadata(&file) {
        if meta.len() >= MAX_LOG_BYTES {
            let old_file = dir.join("editor_debug.log.old");
            let _ = fs::remove_file(&old_file);
            let _ = fs::rename(&file, &old_file);
        }
    }
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(&file) {
        let secs = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        let _ = writeln!(f, "[{secs}] {message}");
    }
}

struct ServerState {
    port: u16,
    token: String,
    shutdown: Arc<Notify>,
}

pub struct FullEditorServer {
    backend: Arc<dyn EditorBackend>,
    state: Mutex<Option<ServerState>>,
    last_activity: Arc<Mutex<Instant>>,
}

impl FullEditorServer {
    pub fn new(backend: Arc<dyn EditorBackend>) -> Self {
        Self {
            backend,
            state: Mutex::new(None),
            last_activity: Arc::new(Mutex::new(Instant::now())),
        }
    }

    pub fn shutdown(&self) {
        if let Ok(mut guard) = self.state.lock() {
            if let Some(st) = guard.take() {
                st.shutdown.notify_waiters();
            }
        }
    }

    fn touch_activity(&self) {
        if let Ok(mut t) = self.last_activity.lock() {
            *t = Instant::now();
        }
    }

    pub async fn ensure_started_arc(self: &Arc<Self>) -> (u16, String) {
        if let Ok(guard) = self.state.lock() {
            if let Some(st) = guard.as_ref() {
                self.touch_activity();
                return (st.port, st.token.clone());
            }
        }

        let listener = match TcpListener::bind(SocketAddr::from(([127, 0, 0, 1], 0))).await {
            Ok(l) => l,
            Err(e) => {
                debug_log(&format!("Failed to bind FullEditorServer: {e}"));
                return (0, String::new());
            }
        };
        let port = listener.local_addr().map(|a| a.port()).unwrap_or(0);
        let token = Uuid::new_v4().simple().to_string();
        let shutdown = Arc::new(Notify::new());

        let (ret_port, ret_token, active_shutdown) = {
            let mut guard = self.state.lock().expect("editor server lock poisoned");
            if let Some(existing) = guard.as_ref() {
                self.touch_activity();
                (existing.port, existing.token.clone(), None)
            } else {
                *guard = Some(ServerState {
                    port,
                    token: token.clone(),
                    shutdown: Arc::clone(&shutdown),
                });
                (port, token, Some(shutdown))
            }
        };

        if let Some(sd) = active_shutdown {
            self.touch_activity();
            debug_log(&format!("Server started on 127.0.0.1:{ret_port}"));
            let backend = Arc::clone(&self.backend);
            let token_for_srv = ret_token.clone();
            let sd_accept = Arc::clone(&sd);
            let act_accept = Arc::clone(&self.last_activity);
            tokio::spawn(async move {
                loop {
                    tokio::select! {
                        _ = sd_accept.notified() => break,
                        res = listener.accept() => {
                            let Ok((stream, _)) = res else {
                                continue;
                            };
                            let b = Arc::clone(&backend);
                            let tk = token_for_srv.clone();
                            let act = Arc::clone(&act_accept);
                            tokio::spawn(async move {
                                let _ = handle_client(stream, b, &tk, act).await;
                            });
                        }
                    }
                }
            });

            let this = Arc::downgrade(self);
            let sd_watch = Arc::clone(&sd);
            let act_watch = Arc::clone(&self.last_activity);
            tokio::spawn(async move {
                loop {
                    tokio::select! {
                        _ = sd_watch.notified() => break,
                        _ = tokio::time::sleep(Duration::from_secs(15)) => {
                            let Some(srv) = this.upgrade() else {
                                break;
                            };
                            if srv.backend.active_inspector_count() > 0 {
                                srv.touch_activity();
                                continue;
                            }
                            let expired = act_watch
                                .lock()
                                .map(|t| t.elapsed() > IDLE_TIMEOUT)
                                .unwrap_or(false);
                            if expired {
                                srv.shutdown();
                                break;
                            }
                        }
                    }
                }
            });
        }

        (ret_port, ret_token)
    }

    pub async fn get_endpoints_arc(self: &Arc<Self>, ctx: &str) -> (String, String, String) {
        let (port, token) = self.ensure_started_arc().await;
        let q = format!("token={}&ctx={}", url_encode(&token), url_encode(ctx));
        let base = format!("http://127.0.0.1:{port}");
        (
            format!("{base}/?{q}"),
            format!("{base}/api/open?{q}"),
            format!("{base}/api/save?{q}"),
        )
    }

    pub async fn open_in_browser_arc(self: &Arc<Self>, ctx: &str) -> (String, bool, Option<String>) {
        let (port, token) = self.ensure_started_arc().await;
        let url = format!(
            "http://127.0.0.1:{port}/?token={}&ctx={}",
            url_encode(&token),
            url_encode(ctx)
        );
        debug_log(&format!("open_in_browser: port={port} ctx={ctx}"));
        let url_clone = url.clone();
        let launch_res = tokio::task::spawn_blocking(move || open_url_system(&url_clone)).await;
        match launch_res {
            Ok(Ok(())) => (url, true, None),
            Ok(Err(e)) => (url, false, Some(e)),
            Err(e) => (url, false, Some(e.to_string())),
        }
    }
}

fn open_url_system(url: &str) -> Result<(), String> {
    // Never pass URL through `cmd /c start` unquoted: `&` in `?token=...&ctx=...` splits the command
    // and silently strips `ctx=...`. Use `rundll32 url.dll,FileProtocolHandler` (direct CreateProcessW,
    // no shell parsing), falling back to `explorer.exe`.
    let mut r = Command::new("rundll32.exe");
    r.args(["url.dll,FileProtocolHandler", url]);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        r.creation_flags(CREATE_NO_WINDOW);
    }
    if r.spawn().is_ok() {
        return Ok(());
    }
    let first_err = "rundll32 spawn failed";
    match Command::new("explorer.exe").arg(url).spawn() {
        Ok(_) => Ok(()),
        Err(e2) => Err(format!("{first_err} / {e2}")),
    }
}

struct HttpRequest {
    method: String,
    target: String,
    body: String,
}

async fn handle_client(
    mut stream: TcpStream,
    backend: Arc<dyn EditorBackend>,
    expected_token: &str,
    last_activity: Arc<Mutex<Instant>>,
) -> std::io::Result<()> {
    let req = match tokio::time::timeout(Duration::from_secs(5), read_http_request(&mut stream)).await {
        Ok(Ok(Some(r))) => r,
        _ => return Ok(()),
    };
    if let Ok(mut t) = last_activity.lock() {
        *t = Instant::now();
    }
    backend.touch_activity();

    let (path, query) = match req.target.split_once('?') {
        Some((p, q)) => (p, q),
        None => (req.target.as_str(), ""),
    };
    let params = parse_query(query);
    let req_token = params.get("token").map(String::as_str).unwrap_or("");
    let ctx = params.get("ctx").map(String::as_str).unwrap_or("");
    let skip_pi = params.get("skipPi").map(String::as_str) == Some("1");

    if req.method == "OPTIONS" && path.to_ascii_lowercase().starts_with("/api/") {
        write_cors_preflight(&mut stream).await?;
        return Ok(());
    }

    if !constant_time_eq(req_token.as_bytes(), expected_token.as_bytes()) {
        write_response(
            &mut stream,
            403,
            "text/plain; charset=utf-8",
            b"Forbidden",
            "no-cache",
        )
        .await?;
        return Ok(());
    }

    match (req.method.as_str(), path) {
        ("POST", "/api/open") => {
            let port = stream.local_addr().map(|a| a.port()).unwrap_or(0);
            let url = format!(
                "http://127.0.0.1:{port}/?token={}&ctx={}",
                url_encode(expected_token),
                url_encode(ctx)
            );
            let url_clone = url.clone();
            let (launched, err) = match tokio::task::spawn_blocking(move || open_url_system(&url_clone)).await {
                Ok(Ok(())) => (true, String::new()),
                Ok(Err(e)) => (false, e),
                Err(e) => (false, e.to_string()),
            };
            let resp = json!({
                "ok": true,
                "launched": launched,
                "url": url,
                "error": err,
            });
            write_json(&mut stream, 200, &resp).await?;
        }
        ("GET", "/") | ("GET", "/index.html") => {
            let raw = load_static_asset("full_editor.html");
            let patched = raw.replace(
                "src=\"/full_editor.js\"",
                &format!("src=\"/full_editor.js?token={}\"", url_encode(expected_token)),
            );
            write_response(
                &mut stream,
                200,
                "text/html; charset=utf-8",
                patched.as_bytes(),
                "no-cache",
            )
            .await?;
        }
        ("GET", "/full_editor.js") => {
            let js = load_static_asset("full_editor.js");
            write_response(
                &mut stream,
                200,
                "application/javascript; charset=utf-8",
                js.as_bytes(),
                "no-cache",
            )
            .await?;
        }
        ("GET", "/api/instances") => {
            let list = backend.get_instances_json();
            write_json(&mut stream, 200, &list).await?;
        }
        ("GET", "/api/state") => match backend.get_state_json(ctx) {
            Some(state) => write_json(&mut stream, 200, &state).await?,
            None => {
                write_response(
                    &mut stream,
                    404,
                    "application/json; charset=utf-8",
                    br#"{"error":"Action context not found"}"#,
                    "no-cache",
                )
                .await?
            }
        },
        ("GET", "/api/preview") => match backend.get_preview_png(ctx) {
            Some(png) if !png.is_empty() => {
                write_response(&mut stream, 200, "image/png", &png, "no-store").await?
            }
            _ => {
                write_response(
                    &mut stream,
                    404,
                    "text/plain; charset=utf-8",
                    b"Preview unavailable",
                    "no-cache",
                )
                .await?
            }
        },
        ("POST", "/api/save") => {
            let body_val: Value = if req.body.trim().is_empty() {
                json!({})
            } else {
                serde_json::from_str(&req.body).unwrap_or_else(|_| json!({}))
            };
            match backend
                .save_settings(ctx.to_string(), body_val, !skip_pi)
                .await
            {
                Some(res) => write_json(&mut stream, 200, &res).await?,
                None => {
                    write_response(
                        &mut stream,
                        404,
                        "application/json; charset=utf-8",
                        br#"{"error":"Action context not found"}"#,
                        "no-cache",
                    )
                    .await?
                }
            }
        }
        ("POST", "/api/simulate") => {
            let body_val: Value = if req.body.trim().is_empty() {
                json!({})
            } else {
                serde_json::from_str(&req.body).unwrap_or_else(|_| json!({}))
            };
            let res = backend
                .simulate_action(ctx.to_string(), body_val)
                .await
                .unwrap_or_else(|| json!({ "ok": false }));
            write_json(&mut stream, 200, &res).await?;
        }
        ("POST", "/api/heartbeat") => {
            write_response(
                &mut stream,
                200,
                "application/json; charset=utf-8",
                br#"{"ok":true}"#,
                "no-cache",
            )
            .await?;
        }
        _ => {
            write_response(
                &mut stream,
                404,
                "text/plain; charset=utf-8",
                b"Not found",
                "no-cache",
            )
            .await?;
        }
    }

    Ok(())
}

fn load_static_asset(file_name: &str) -> String {
    let mut candidates = Vec::new();
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            candidates.push(dir.join(file_name));
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        candidates.push(cwd.join(file_name));
        candidates.push(cwd.join("plugin").join("assets").join("sdPlugin").join(file_name));
    }

    for path in candidates {
        if let Ok(contents) = fs::read_to_string(&path) {
            return contents;
        }
    }
    debug_log(&format!("Missing static asset: {file_name}"));
    format!("/* Missing asset: {file_name} */")
}

async fn read_http_request(stream: &mut TcpStream) -> std::io::Result<Option<HttpRequest>> {
    let mut buf = Vec::with_capacity(1024);
    let mut single = [0u8; 1];
    let mut header_end = None;

    while buf.len() < MAX_HEADER_BYTES {
        let n = stream.read(&mut single).await?;
        if n == 0 {
            return Ok(None);
        }
        buf.push(single[0]);
        let len = buf.len();
        if len >= 4 && &buf[len - 4..len] == b"\r\n\r\n" {
            header_end = Some(len);
            break;
        }
    }
    let Some(_) = header_end else {
        return Ok(None);
    };

    let header_text = String::from_utf8_lossy(&buf);
    let mut lines = header_text.split("\r\n").filter(|l| !l.is_empty());
    let Some(req_line) = lines.next() else {
        return Ok(None);
    };
    let mut parts = req_line.split_whitespace();
    let Some(method) = parts.next() else {
        return Ok(None);
    };
    let Some(target) = parts.next() else {
        return Ok(None);
    };

    let mut content_length = 0usize;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                content_length = v.trim().parse::<usize>().unwrap_or(0);
            }
        }
    }

    let mut body = String::new();
    if content_length > 0 && content_length <= MAX_BODY_BYTES {
        let mut body_buf = vec![0u8; content_length];
        stream.read_exact(&mut body_buf).await?;
        body = String::from_utf8_lossy(&body_buf).into_owned();
    }

    Ok(Some(HttpRequest {
        method: method.to_ascii_uppercase(),
        target: target.to_string(),
        body,
    }))
}

pub fn parse_query(query: &str) -> HashMap<String, String> {
    let mut map = HashMap::new();
    for pair in query.split('&').filter(|p| !p.is_empty()) {
        if let Some((k, v)) = pair.split_once('=') {
            map.insert(url_decode(k).to_ascii_lowercase(), url_decode(v));
        } else {
            map.insert(url_decode(pair).to_ascii_lowercase(), String::new());
        }
    }
    map
}

fn url_encode(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for b in s.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(b as char);
            }
            _ => {
                out.push_str(&format!("%{b:02X}"));
            }
        }
    }
    out
}

fn url_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            b'%' if i + 2 < bytes.len() => {
                if let Ok(hex) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                    if let Ok(val) = u8::from_str_radix(hex, 16) {
                        out.push(val);
                        i += 3;
                        continue;
                    }
                }
                out.push(b'%');
                i += 1;
            }
            b => {
                out.push(b);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

async fn write_cors_preflight(stream: &mut TcpStream) -> std::io::Result<()> {
    let header = concat!(
        "HTTP/1.1 204 No Content\r\n",
        "Access-Control-Allow-Origin: *\r\n",
        "Access-Control-Allow-Methods: GET, POST, OPTIONS\r\n",
        "Access-Control-Allow-Headers: Content-Type\r\n",
        "Access-Control-Max-Age: 600\r\n",
        "Connection: close\r\n\r\n"
    );
    stream.write_all(header.as_bytes()).await?;
    stream.flush().await
}

async fn write_json(stream: &mut TcpStream, status_code: u16, value: &Value) -> std::io::Result<()> {
    let body = serde_json::to_vec(value).unwrap_or_else(|_| b"{}".to_vec());
    write_response(
        stream,
        status_code,
        "application/json; charset=utf-8",
        &body,
        "no-cache",
    )
    .await
}

async fn write_response(
    stream: &mut TcpStream,
    status_code: u16,
    content_type: &str,
    body: &[u8],
    cache_control: &str,
) -> std::io::Result<()> {
    let status_text = match status_code {
        200 => "OK",
        403 => "Forbidden",
        404 => "Not Found",
        _ => "OK",
    };
    let header = format!(
        "HTTP/1.1 {status_code} {status_text}\r\n\
         Content-Type: {content_type}\r\n\
         Content-Length: {}\r\n\
         Cache-Control: {cache_control}\r\n\
         Access-Control-Allow-Origin: *\r\n\
         X-Content-Type-Options: nosniff\r\n\
         Connection: close\r\n\r\n",
        body.len()
    );
    stream.write_all(header.as_bytes()).await?;
    if !body.is_empty() {
        stream.write_all(body).await?;
    }
    stream.flush().await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn query_parsing_and_case_insensitive_keys() {
        let map = parse_query("token=abc123&ctx=hello%20world+1&skipPi=1");
        assert_eq!(map.get("token").map(String::as_str), Some("abc123"));
        assert_eq!(map.get("ctx").map(String::as_str), Some("hello world 1"));
        assert_eq!(map.get("skippi").map(String::as_str), Some("1"));
    }

    #[test]
    fn constant_time_eq_works() {
        assert!(constant_time_eq(b"deadbeef", b"deadbeef"));
        assert!(!constant_time_eq(b"deadbeef", b"deadbeeg"));
        assert!(!constant_time_eq(b"short", b"longer"));
    }
}
