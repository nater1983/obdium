//! Offline AI mechanic.
//!
//! Talks to an Ollama server running on this machine (127.0.0.1:11434).
//! Nothing leaves the laptop. If the server is not running, it is started
//! from the usual install locations. Answers are streamed to the frontend
//! token by token, because a small model on a laptop CPU writes only a few
//! words per second.
//!
//! Frontend → backend events:
//!   ai-get-status {start}         check the engine (and start it if asked)
//!   ai-warmup                     load the model into memory ahead of time
//!   ai-ask {id, messages, max_tokens?, temperature?, format?}
//!                                 ask a question (cancels the one running);
//!                                 `format` is a JSON schema for structured output
//!   ai-cancel                     stop the running answer
//! Backend → frontend events:
//!   ai-status, ai-token {id, text}, ai-done {id, ok, cancelled, error, ...}

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    io::{self, BufRead, BufReader, Read, Write},
    net::{Shutdown, SocketAddr, TcpStream},
    path::PathBuf,
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
    thread,
    time::{Duration, Instant},
};
use tauri::{Emitter, Listener, WebviewWindow};

const ADDR: &str = "127.0.0.1:11434";

/// Models tried in order when OBDIUM_AI_MODEL is not set. The instruct
/// build answers directly; the plain qwen3 tags "think" first, which is
/// far too slow on a laptop CPU.
const PREFERRED_MODELS: &[&str] = &[
    "qwen3:4b-instruct",
    "qwen3:4b-instruct-2507-q4_K_M",
    "qwen3:1.7b",
    "qwen3:4b",
];

/// How long the model stays in memory after the last question. It uses
/// about 3 GB of this laptop's 8 GB, so it is released fairly soon.
const KEEP_ALIVE: &str = "5m";
const CONTEXT_TOKENS: u32 = 4096;

static CURRENT_ID: AtomicU64 = AtomicU64::new(0);
/// The socket of the answer being streamed, so it can be cut off at once.
static ACTIVE: Mutex<Option<(u64, TcpStream)>> = Mutex::new(None);
/// Only one answer is generated at a time: the CPU is the bottleneck.
static GENERATE_LOCK: Mutex<()> = Mutex::new(());
static SERVER_SPAWNED: AtomicBool = AtomicBool::new(false);

#[derive(Serialize, Clone, Default)]
struct AiStatus {
    /// "ready" | "starting" | "no-server" | "no-model"
    state: &'static str,
    model: Option<String>,
    /// The model is already in memory, so the next answer starts quickly.
    loaded: bool,
    message: String,
}

#[derive(Deserialize)]
struct StatusPayload {
    #[serde(default)]
    start: bool,
}

#[derive(Deserialize)]
struct AskPayload {
    id: u64,
    messages: Vec<Value>,
    #[serde(default)]
    max_tokens: Option<u32>,
    #[serde(default)]
    temperature: Option<f32>,
    /// Optional JSON schema (or "json") passed to Ollama's structured
    /// output, so the model's answer can be parsed by the repair planner.
    #[serde(default)]
    format: Option<Value>,
}

#[derive(Serialize, Clone)]
struct TokenPayload {
    id: u64,
    text: String,
}

#[derive(Serialize, Clone, Default)]
struct DonePayload {
    id: u64,
    ok: bool,
    cancelled: bool,
    error: Option<String>,
    model: Option<String>,
    tokens: u64,
    seconds: f64,
}

// ---------- Minimal HTTP/1.1 client (localhost only) ----------

/// Decodes a `Transfer-Encoding: chunked` body.
struct Chunked<R: BufRead> {
    inner: R,
    left: usize,
    done: bool,
}

impl<R: BufRead> Read for Chunked<R> {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.done || buf.is_empty() {
            return Ok(0);
        }
        if self.left == 0 {
            let mut line = String::new();
            if self.inner.read_line(&mut line)? == 0 {
                self.done = true;
                return Ok(0);
            }
            let size_hex = line.trim().split(';').next().unwrap_or("0");
            let size = usize::from_str_radix(size_hex, 16)
                .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "bad chunk size"))?;
            if size == 0 {
                self.done = true;
                return Ok(0);
            }
            self.left = size;
        }
        let max = buf.len().min(self.left);
        let n = self.inner.read(&mut buf[..max])?;
        if n == 0 {
            self.done = true;
            return Ok(0);
        }
        self.left -= n;
        if self.left == 0 {
            let mut crlf = String::new();
            self.inner.read_line(&mut crlf)?;
        }
        Ok(n)
    }
}

/// Sends one request. Returns the status code and a reader for the body.
/// When `register` is given, the socket is stored so `cancel` can close it.
fn http(
    method: &str,
    path: &str,
    body: Option<&Value>,
    read_timeout: Duration,
    register: Option<u64>,
) -> io::Result<(u16, Box<dyn BufRead + Send>)> {
    let addr: SocketAddr = ADDR.parse().expect("valid address");
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_secs(2))?;
    stream.set_read_timeout(Some(read_timeout))?;
    if let Some(id) = register {
        *ACTIVE.lock().unwrap() = Some((id, stream.try_clone()?));
        // Cancelled between the question arriving and the socket opening.
        if CURRENT_ID.load(Ordering::SeqCst) != id {
            return Err(io::Error::new(io::ErrorKind::Interrupted, "cancelled"));
        }
    }

    let body = body.map(|b| b.to_string()).unwrap_or_default();
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\nHost: {ADDR}\r\nContent-Type: application/json\r\n\
         Content-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )?;
    stream.flush()?;

    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader.read_line(&mut line)?;
    let status = line
        .split_whitespace()
        .nth(1)
        .and_then(|c| c.parse().ok())
        .unwrap_or(0);

    let mut chunked = false;
    loop {
        line.clear();
        if reader.read_line(&mut line)? == 0 {
            break;
        }
        let header = line.trim_end().to_ascii_lowercase();
        if header.is_empty() {
            break;
        }
        if header.starts_with("transfer-encoding:") && header.contains("chunked") {
            chunked = true;
        }
    }

    if chunked {
        let decoded = Chunked { inner: reader, left: 0, done: false };
        Ok((status, Box::new(BufReader::new(decoded))))
    } else {
        Ok((status, Box::new(reader)))
    }
}

fn get_json(path: &str) -> io::Result<Value> {
    let (status, mut body) = http("GET", path, None, Duration::from_secs(5), None)?;
    let mut text = String::new();
    body.read_to_string(&mut text)?;
    if status != 200 {
        return Err(io::Error::other(format!("HTTP {status}")));
    }
    serde_json::from_str(&text).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))
}

fn error_text(body: &str) -> String {
    serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|v| v["error"].as_str().map(str::to_owned))
        .unwrap_or_else(|| body.trim().chars().take(200).collect())
}

// ---------- Engine management ----------

fn server_running() -> bool {
    get_json("/api/version").is_ok()
}

fn ollama_binary() -> Option<PathBuf> {
    let mut candidates: Vec<PathBuf> = Vec::new();
    if let Ok(p) = std::env::var("OLLAMA_BIN") {
        candidates.push(PathBuf::from(p));
    }
    if let Ok(home) = std::env::var("HOME") {
        candidates.push(PathBuf::from(&home).join(".local/ollama/bin/ollama"));
        candidates.push(PathBuf::from(&home).join(".local/bin/ollama"));
    }
    candidates.push(PathBuf::from("/usr/local/bin/ollama"));
    candidates.push(PathBuf::from("/usr/bin/ollama"));
    if let Some(path) = std::env::var_os("PATH") {
        candidates.extend(std::env::split_paths(&path).map(|d| d.join("ollama")));
    }
    candidates.into_iter().find(|p| p.is_file())
}

/// Starts `ollama serve` if it is not running. Returns false if there is
/// no Ollama install or it did not come up within 20 seconds.
fn ensure_server() -> bool {
    if server_running() {
        return true;
    }
    if !SERVER_SPAWNED.swap(true, Ordering::SeqCst) {
        let Some(bin) = ollama_binary() else {
            SERVER_SPAWNED.store(false, Ordering::SeqCst);
            return false;
        };
        println!("[AI] starting {} serve", bin.display());
        if Command::new(&bin)
            .arg("serve")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
            .is_err()
        {
            SERVER_SPAWNED.store(false, Ordering::SeqCst);
            return false;
        }
    }
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(20) {
        if server_running() {
            return true;
        }
        thread::sleep(Duration::from_millis(400));
    }
    false
}

fn installed_models() -> Vec<String> {
    get_json("/api/tags")
        .ok()
        .and_then(|v| v["models"].as_array().cloned())
        .unwrap_or_default()
        .iter()
        .filter_map(|m| m["name"].as_str().map(str::to_owned))
        .collect()
}

fn choose_model(installed: &[String]) -> Option<String> {
    let matches = |want: &str| {
        installed
            .iter()
            .find(|have| *have == want || have.as_str() == format!("{want}:latest"))
            .cloned()
    };
    if let Ok(want) = std::env::var("OBDIUM_AI_MODEL") {
        if let Some(m) = matches(&want) {
            return Some(m);
        }
    }
    PREFERRED_MODELS
        .iter()
        .find_map(|want| matches(want))
        .or_else(|| installed.iter().find(|m| !m.contains("embed")).cloned())
}

fn model_loaded(model: &str) -> bool {
    get_json("/api/ps")
        .ok()
        .and_then(|v| v["models"].as_array().cloned())
        .unwrap_or_default()
        .iter()
        .any(|m| m["name"].as_str() == Some(model) || m["model"].as_str() == Some(model))
}

fn status(start: bool) -> AiStatus {
    let up = if start { ensure_server() } else { server_running() };
    if !up {
        let installed = ollama_binary().is_some();
        return AiStatus {
            state: "no-server",
            message: if installed {
                "The AI engine (Ollama) did not start.".into()
            } else {
                "The AI engine (Ollama) is not installed.".into()
            },
            ..Default::default()
        };
    }
    let Some(model) = choose_model(&installed_models()) else {
        return AiStatus {
            state: "no-model",
            message: "No AI model is installed. Run: ollama pull qwen3:4b-instruct".into(),
            ..Default::default()
        };
    };
    AiStatus {
        state: "ready",
        loaded: model_loaded(&model),
        message: String::new(),
        model: Some(model),
    }
}

/// Thinking-capable qwen3 tags must be told not to think, or the answer
/// takes minutes on this hardware.
fn wants_no_think(model: &str) -> bool {
    model.starts_with("qwen3:") && !model.contains("instruct")
}

// ---------- Asking ----------

fn cancel_active() {
    if let Some((_, stream)) = ACTIVE.lock().unwrap().take() {
        let _ = stream.shutdown(Shutdown::Both);
    }
}

fn run_ask(window: &WebviewWindow, ask: AskPayload) {
    let id = ask.id;
    let started = Instant::now();
    let _guard = GENERATE_LOCK.lock().unwrap_or_else(|e| e.into_inner());
    let mut done = DonePayload { id, ..Default::default() };

    let finish = |mut done: DonePayload| {
        done.seconds = started.elapsed().as_secs_f64();
        let mut active = ACTIVE.lock().unwrap();
        if matches!(&*active, Some((active_id, _)) if *active_id == id) {
            *active = None;
        }
        drop(active);
        let _ = window.emit("local-ai-done", done);
    };

    if CURRENT_ID.load(Ordering::SeqCst) != id {
        done.cancelled = true;
        return finish(done);
    }

    let st = status(true);
    let _ = window.emit("local-ai-status", st.clone());
    let Some(model) = st.model.clone() else {
        done.error = Some(st.message);
        return finish(done);
    };
    done.model = Some(model.clone());

    let mut body = json!({
        "model": model,
        "messages": ask.messages,
        "stream": true,
        "keep_alive": KEEP_ALIVE,
        "options": {
            "num_ctx": CONTEXT_TOKENS,
            "num_predict": ask.max_tokens.unwrap_or(350).clamp(16, 1024),
            "temperature": ask.temperature.unwrap_or(0.3).clamp(0.0, 1.5),
        },
    });
    if wants_no_think(&model) {
        body["think"] = json!(false);
    }
    if let Some(format) = ask.format.clone().filter(|f| !f.is_null()) {
        body["format"] = format;
    }

    // Loading the model and reading a long prompt can take a minute or
    // two on this CPU before the first word appears.
    let (code, mut reader) =
        match http("POST", "/api/chat", Some(&body), Duration::from_secs(300), Some(id)) {
            Ok(r) => r,
            Err(e) => {
                done.cancelled = CURRENT_ID.load(Ordering::SeqCst) != id;
                if !done.cancelled {
                    done.error = Some(format!("Could not reach the AI engine: {e}"));
                }
                return finish(done);
            }
        };

    if code != 200 {
        let mut text = String::new();
        let _ = reader.read_to_string(&mut text);
        done.error = Some(error_text(&text));
        return finish(done);
    }

    let mut line = String::new();
    loop {
        line.clear();
        let read = reader.read_line(&mut line);
        if CURRENT_ID.load(Ordering::SeqCst) != id {
            done.cancelled = true;
            break;
        }
        match read {
            Ok(0) => {
                done.ok = true;
                break;
            }
            Ok(_) => {}
            Err(e) => {
                done.error = Some(format!("The AI engine stopped answering: {e}"));
                break;
            }
        }
        let Ok(v) = serde_json::from_str::<Value>(line.trim()) else { continue };
        if let Some(err) = v["error"].as_str() {
            done.error = Some(err.to_owned());
            break;
        }
        if let Some(text) = v["message"]["content"].as_str() {
            if !text.is_empty() {
                let _ = window.emit("local-ai-token", TokenPayload { id, text: text.to_owned() });
            }
        }
        if v["done"].as_bool() == Some(true) {
            done.ok = true;
            done.tokens = v["eval_count"].as_u64().unwrap_or(0);
            break;
        }
    }
    finish(done);
}

// ---------- Event wiring ----------

pub fn listen_ai(window: &Arc<WebviewWindow>) {
    let w = Arc::clone(window);
    window.listen("local-ai-get-status", move |event| {
        let start = serde_json::from_str::<StatusPayload>(event.payload())
            .map(|p| p.start)
            .unwrap_or(false);
        let w = Arc::clone(&w);
        thread::spawn(move || {
            if start && !server_running() {
                let _ = w.emit(
                    "local-ai-status",
                    AiStatus { state: "starting", ..Default::default() },
                );
            }
            let _ = w.emit("local-ai-status", status(start));
        });
    });

    let w = Arc::clone(window);
    window.listen("local-ai-warmup", move |_| {
        let w = Arc::clone(&w);
        thread::spawn(move || {
            let st = status(true);
            if let (Some(model), false) = (st.model.clone(), st.loaded) {
                let _ = w.emit("local-ai-status", st);
                // An empty generate request just loads the model.
                let body = json!({ "model": model, "keep_alive": KEEP_ALIVE });
                if let Ok((_, mut r)) =
                    http("POST", "/api/generate", Some(&body), Duration::from_secs(120), None)
                {
                    let _ = io::copy(&mut r, &mut io::sink());
                }
            }
            let _ = w.emit("local-ai-status", status(false));
        });
    });

    let w = Arc::clone(window);
    window.listen("local-ai-ask", move |event| {
        let ask: AskPayload = match serde_json::from_str(event.payload()) {
            Ok(a) => a,
            Err(e) => {
                println!("[AI] bad ai-ask payload: {e}");
                return;
            }
        };
        // A new question replaces the one being answered.
        CURRENT_ID.store(ask.id, Ordering::SeqCst);
        cancel_active();
        let w = Arc::clone(&w);
        thread::spawn(move || run_ask(&w, ask));
    });

    window.listen("local-ai-cancel", move |_| {
        CURRENT_ID.store(0, Ordering::SeqCst);
        cancel_active();
    });
}
