//! Model Context Protocol client: stdio servers (a local program such as `tellus --mcp`) and
//! Streamable-HTTP servers (a URL). Also a minimal stdio server loop so this program can offer
//! its own tools to Claude Code and Codex.
//!
//! Only the parts the harness needs: `initialize`, `tools/list`, `tools/call`.

use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

pub const PROTOCOL: &str = "2025-03-26";

/// On Windows a program started from the window (which has no console) would open a console
/// window of its own; this keeps it hidden. A program with its own window still shows it.
/// Ends an HTTP connection the server is done with, so the client sees the end of the reply
/// at once. Dropping the stream only closes this process's handle; on Windows another process
/// can still hold the connection (a plugin program started during the request did, here),
/// and the client would then wait for that program to exit. `shutdown` ends the connection
/// itself, whoever else holds it.
pub fn close_connection(stream: &std::net::TcpStream) {
    let _ = stream.shutdown(std::net::Shutdown::Both);
}

pub fn hide_console(cmd: &mut Command) -> &mut Command {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        cmd.creation_flags(CREATE_NO_WINDOW);
    }
    cmd
}

/// The program to start for a command as written in a plugin's settings. On Windows a bare
/// name such as `npx` or `uvx` is often a `.cmd` script, which starting the name alone does
/// not find (only `.exe` is tried), so the PATH is searched for each of PATHEXT's endings.
pub fn resolve_command(command: &str) -> std::path::PathBuf {
    let p = std::path::PathBuf::from(command);
    if !cfg!(windows) || p.extension().is_some() || p.components().count() > 1 {
        return p;
    }
    let exts = std::env::var("PATHEXT").unwrap_or_else(|_| ".COM;.EXE;.BAT;.CMD".into());
    let path = std::env::var_os("PATH").unwrap_or_default();
    for dir in std::env::split_paths(&path) {
        for ext in exts.split(';').filter(|e| !e.is_empty()) {
            let c = dir.join(format!("{command}{}", ext.to_ascii_lowercase()));
            if c.is_file() {
                return c;
            }
        }
    }
    p
}

/// How to start or reach a server; the "plugins" an agent can be equipped with.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Default)]
#[serde(default)]
pub struct ServerConfig {
    pub name: String,
    pub description: String,
    /// stdio: the program and its arguments.
    pub command: String,
    pub args: Vec<String>,
    pub env: HashMap<String, String>,
    pub cwd: String,
    /// http: the endpoint (used when `command` is empty).
    pub url: String,
    pub headers: HashMap<String, String>,
    pub enabled: bool,
    /// Seconds allowed for one tool call (FE analyses can take minutes).
    pub timeout_s: u64,
}

impl ServerConfig {
    pub fn is_http(&self) -> bool {
        self.command.trim().is_empty() && !self.url.trim().is_empty()
    }
    fn timeout(&self) -> Duration {
        Duration::from_secs(if self.timeout_s == 0 { 600 } else { self.timeout_s })
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ToolInfo {
    pub name: String,
    #[serde(default)]
    pub description: String,
    #[serde(rename = "inputSchema", default = "empty_schema")]
    pub input_schema: Value,
}

fn empty_schema() -> Value {
    json!({"type": "object", "properties": {}})
}

/// The result of a tool call: its text and any images (base64 + MIME type).
#[derive(Debug, Clone, Default)]
pub struct CallResult {
    pub text: String,
    pub images: Vec<(String, String)>,
    pub is_error: bool,
}

pub fn parse_call_result(v: &Value) -> CallResult {
    let mut out = CallResult { is_error: v.get("isError").and_then(|b| b.as_bool()).unwrap_or(false), ..Default::default() };
    let mut texts = vec![];
    if let Some(arr) = v.get("content").and_then(|c| c.as_array()) {
        for c in arr {
            match c.get("type").and_then(|t| t.as_str()) {
                Some("text") => texts.push(c.get("text").and_then(|t| t.as_str()).unwrap_or("").to_string()),
                Some("image") => out.images.push((
                    c.get("data").and_then(|t| t.as_str()).unwrap_or("").to_string(),
                    c.get("mimeType").and_then(|t| t.as_str()).unwrap_or("image/png").to_string(),
                )),
                Some("resource") => texts.push(c.pointer("/resource/text").and_then(|t| t.as_str()).unwrap_or("").to_string()),
                _ => {}
            }
        }
    }
    if texts.is_empty() {
        if let Some(s) = v.get("structuredContent") {
            texts.push(s.to_string());
        }
    }
    out.text = texts.join("\n");
    out
}

enum Transport {
    Stdio { child: Child, stdin: ChildStdin, pending: Arc<Mutex<HashMap<u64, Sender<Value>>>>, stderr: Arc<Mutex<String>> },
    Http { agent: ureq::Agent, url: String, headers: HashMap<String, String>, session: Option<String> },
}

/// A connected server.
pub struct Client {
    pub config: ServerConfig,
    pub server_name: String,
    pub tools: Vec<ToolInfo>,
    transport: Mutex<Transport>,
    next_id: Mutex<u64>,
}

impl Client {
    pub fn connect(config: &ServerConfig) -> Result<Client, String> {
        let transport = if config.is_http() {
            let agent = ureq::AgentBuilder::new().timeout_connect(Duration::from_secs(15)).timeout(config.timeout()).build();
            Transport::Http { agent, url: config.url.clone(), headers: config.headers.clone(), session: None }
        } else {
            spawn_stdio(config)?
        };
        let mut c = Client { config: config.clone(), server_name: String::new(), tools: vec![], transport: Mutex::new(transport), next_id: Mutex::new(1) };
        let init = c.request(
            "initialize",
            json!({"protocolVersion": PROTOCOL, "capabilities": {}, "clientInfo": {"name": "tellushive", "version": env!("CARGO_PKG_VERSION")}}),
            Duration::from_secs(60),
        )?;
        c.server_name = init.pointer("/serverInfo/name").and_then(|n| n.as_str()).unwrap_or(&config.name).to_string();
        c.notify("notifications/initialized", json!({}))?;
        c.refresh_tools()?;
        Ok(c)
    }

    pub fn refresh_tools(&mut self) -> Result<(), String> {
        let mut tools = vec![];
        let mut cursor: Option<String> = None;
        loop {
            let params = match &cursor {
                Some(c) => json!({"cursor": c}),
                None => json!({}),
            };
            let r = self.request("tools/list", params, Duration::from_secs(60))?;
            if let Some(arr) = r.get("tools") {
                let page: Vec<ToolInfo> = serde_json::from_value(arr.clone()).map_err(|e| format!("tools/list: {e}"))?;
                tools.extend(page);
            }
            cursor = r.get("nextCursor").and_then(|c| c.as_str()).map(String::from);
            if cursor.is_none() {
                break;
            }
        }
        self.tools = tools;
        Ok(())
    }

    pub fn call(&self, tool: &str, args: Value) -> Result<CallResult, String> {
        self.call_until(tool, args, None)
    }

    /// A tool call that `cancel` can interrupt: the server is told (MCP
    /// `notifications/cancelled`) and given a few seconds to answer; a stdio server that
    /// still has not answered is ended, because it would go on with the work and hold up
    /// every later call. The error is then "cancelled".
    pub fn call_until(&self, tool: &str, args: Value, cancel: Option<&AtomicBool>) -> Result<CallResult, String> {
        let r = self.request_until("tools/call", json!({"name": tool, "arguments": args}), self.config.timeout(), cancel)?;
        Ok(parse_call_result(&r))
    }

    /// Whether the server is still running (an HTTP server is taken to be).
    pub fn is_alive(&self) -> bool {
        match &mut *self.transport.lock().unwrap_or_else(|e| e.into_inner()) {
            Transport::Stdio { child, .. } => matches!(child.try_wait(), Ok(None)),
            Transport::Http { .. } => true,
        }
    }

    fn id(&self) -> u64 {
        let mut n = self.next_id.lock().unwrap_or_else(|e| e.into_inner());
        *n += 1;
        *n
    }

    fn notify(&self, method: &str, params: Value) -> Result<(), String> {
        let msg = json!({"jsonrpc": "2.0", "method": method, "params": params});
        let mut t = self.transport.lock().map_err(|_| "transport poisoned")?;
        match &mut *t {
            Transport::Stdio { stdin, .. } => write_line(stdin, &msg),
            Transport::Http { agent, url, headers, session } => {
                let _ = http_post(agent, url, headers, session, &msg);
                Ok(())
            }
        }
    }

    fn request(&self, method: &str, params: Value, timeout: Duration) -> Result<Value, String> {
        self.request_until(method, params, timeout, None)
    }

    fn request_until(&self, method: &str, params: Value, timeout: Duration, cancel: Option<&AtomicBool>) -> Result<Value, String> {
        let id = self.id();
        let msg = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        let rx: Receiver<Value>;
        {
            let mut t = self.transport.lock().map_err(|_| "transport poisoned")?;
            match &mut *t {
                Transport::Stdio { stdin, pending, child, stderr } => {
                    if let Ok(Some(status)) = child.try_wait() {
                        let err = stderr.lock().map(|s| s.clone()).unwrap_or_default();
                        return Err(format!("server '{}' exited ({status}). {}", self.config.name, tail(&err, 600)));
                    }
                    let (tx, r) = mpsc::channel();
                    pending.lock().map_err(|_| "poisoned")?.insert(id, tx);
                    write_line(stdin, &msg)?;
                    rx = r;
                }
                Transport::Http { agent, url, headers, session } => {
                    let v = http_post(agent, url, headers, session, &msg)?.ok_or_else(|| format!("{method}: empty HTTP reply"))?;
                    return unwrap_rpc(v, method);
                }
            }
        }
        let stopped = || cancel.is_some_and(|c| c.load(Ordering::Relaxed));
        let t0 = Instant::now();
        let v = loop {
            match rx.recv_timeout(Duration::from_millis(200)) {
                Ok(v) => break v,
                Err(RecvTimeoutError::Disconnected) => return Err(format!("{method}: '{}' closed the connection", self.config.name)),
                Err(RecvTimeoutError::Timeout) => {}
            }
            if stopped() {
                let _ = self.notify("notifications/cancelled", json!({"requestId": id, "reason": "stopped by the engineer"}));
                if rx.recv_timeout(Duration::from_secs(3)).is_err() {
                    self.forget(id);
                    self.kill();
                }
                return Err("cancelled".into());
            }
            if t0.elapsed() >= timeout {
                self.forget(id);
                return Err(format!("{method}: no reply from '{}' within {} s", self.config.name, timeout.as_secs()));
            }
        };
        unwrap_rpc(v, method)
    }

    /// Drops the reply slot of a request no one waits for any more.
    fn forget(&self, id: u64) {
        if let Transport::Stdio { pending, .. } = &*self.transport.lock().unwrap_or_else(|e| e.into_inner()) {
            if let Ok(mut p) = pending.lock() {
                p.remove(&id);
            }
        }
    }

    /// Ends a stdio server (its later calls then fail, and the caller starts a new one).
    pub fn kill(&self) {
        if let Transport::Stdio { child, .. } = &mut *self.transport.lock().unwrap_or_else(|e| e.into_inner()) {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// The server's stderr so far (stdio only), for the plugin panel.
    pub fn stderr(&self) -> String {
        match &*self.transport.lock().unwrap_or_else(|e| e.into_inner()) {
            Transport::Stdio { stderr, .. } => stderr.lock().map(|s| s.clone()).unwrap_or_default(),
            _ => String::new(),
        }
    }
}

impl Drop for Client {
    fn drop(&mut self) {
        if let Ok(mut t) = self.transport.lock() {
            if let Transport::Stdio { child, .. } = &mut *t {
                let _ = child.kill();
                let _ = child.wait();
            }
        }
    }
}

fn tail(s: &str, n: usize) -> String {
    let c: Vec<char> = s.chars().collect();
    c[c.len().saturating_sub(n)..].iter().collect()
}

fn unwrap_rpc(v: Value, method: &str) -> Result<Value, String> {
    if let Some(e) = v.get("error") {
        return Err(format!("{method}: {}", e.get("message").and_then(|m| m.as_str()).unwrap_or(&e.to_string())));
    }
    Ok(v.get("result").cloned().unwrap_or(Value::Null))
}

fn write_line(w: &mut impl Write, v: &Value) -> Result<(), String> {
    let mut s = serde_json::to_string(v).map_err(|e| e.to_string())?;
    s.push('\n');
    w.write_all(s.as_bytes()).and_then(|_| w.flush()).map_err(|e| format!("write to server: {e}"))
}

fn spawn_stdio(cfg: &ServerConfig) -> Result<Transport, String> {
    let mut cmd = Command::new(resolve_command(&cfg.command));
    hide_console(&mut cmd);
    cmd.args(&cfg.args).envs(&cfg.env).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    if !cfg.cwd.trim().is_empty() {
        cmd.current_dir(&cfg.cwd);
    }
    let mut child = cmd.spawn().map_err(|e| format!("cannot start '{}': {e}", cfg.command))?;
    let stdin = child.stdin.take().ok_or("no stdin")?;
    let stdout = child.stdout.take().ok_or("no stdout")?;
    let err_pipe = child.stderr.take().ok_or("no stderr")?;
    let pending: Arc<Mutex<HashMap<u64, Sender<Value>>>> = Arc::default();
    let stderr: Arc<Mutex<String>> = Arc::default();
    let p = pending.clone();
    std::thread::spawn(move || {
        for line in BufReader::new(stdout).lines() {
            let Ok(line) = line else { break };
            let Ok(v) = serde_json::from_str::<Value>(line.trim()) else { continue };
            // a reply carries our id; server requests and notifications are ignored
            if v.get("method").is_none() {
                if let Some(id) = v.get("id").and_then(|i| i.as_u64()) {
                    if let Some(tx) = p.lock().ok().and_then(|mut m| m.remove(&id)) {
                        let _ = tx.send(v);
                    }
                }
            }
        }
    });
    let e = stderr.clone();
    std::thread::spawn(move || {
        for line in BufReader::new(err_pipe).lines().map_while(Result::ok) {
            if let Ok(mut s) = e.lock() {
                s.push_str(&line);
                s.push('\n');
                if s.len() > 64_000 {
                    let cut = s.len() - 32_000;
                    let cut = (cut..s.len()).find(|i| s.is_char_boundary(*i)).unwrap_or(0);
                    s.drain(..cut);
                }
            }
        }
    });
    Ok(Transport::Stdio { child, stdin, pending, stderr })
}

/// POSTs one JSON-RPC message; the reply may be JSON or an SSE stream.
fn http_post(agent: &ureq::Agent, url: &str, headers: &HashMap<String, String>, session: &mut Option<String>, msg: &Value) -> Result<Option<Value>, String> {
    let mut req = agent.post(url).set("Content-Type", "application/json").set("Accept", "application/json, text/event-stream").set("MCP-Protocol-Version", PROTOCOL);
    for (k, v) in headers {
        req = req.set(k, v);
    }
    if let Some(s) = session.as_ref() {
        req = req.set("Mcp-Session-Id", s);
    }
    let r = req.send_string(&msg.to_string()).map_err(|e| match e {
        ureq::Error::Status(c, r) => format!("HTTP {c}: {}", r.into_string().unwrap_or_default().chars().take(300).collect::<String>()),
        e => e.to_string(),
    })?;
    if let Some(s) = r.header("Mcp-Session-Id") {
        *session = Some(s.to_string());
    }
    if r.status() == 202 {
        return Ok(None);
    }
    let ctype = r.content_type().to_string();
    let body = r.into_string().map_err(|e| e.to_string())?;
    if ctype.contains("event-stream") {
        let want = msg.get("id").cloned();
        let mut data = String::new();
        for line in body.lines().chain(std::iter::once("")) {
            if let Some(d) = line.strip_prefix("data:") {
                data.push_str(d.trim_start());
            } else if line.trim().is_empty() && !data.is_empty() {
                if let Ok(v) = serde_json::from_str::<Value>(&data) {
                    if v.get("id") == want.as_ref() {
                        return Ok(Some(v));
                    }
                }
                data.clear();
            }
        }
        return Err("SSE stream ended without a reply".into());
    }
    if body.trim().is_empty() {
        return Ok(None);
    }
    serde_json::from_str(&body).map(Some).map_err(|e| format!("bad JSON from server: {e}"))
}

// ------------------------------------------------------------------ server

/// A tool this program offers over MCP.
pub struct ServedTool {
    pub info: ToolInfo,
    pub run: Box<dyn Fn(Value) -> Result<String, String> + Send + Sync>,
}

/// Answers one JSON-RPC message to the server; None for a notification.
pub fn handle(name: &str, tools: &[ServedTool], v: &Value) -> Option<Value> {
    let id = v.get("id").cloned()?;
    let method = v.get("method").and_then(|m| m.as_str()).unwrap_or("");
    let result = match method {
        "initialize" => Ok(json!({"protocolVersion": v.pointer("/params/protocolVersion").cloned().unwrap_or(json!(PROTOCOL)),
            "capabilities": {"tools": {}}, "serverInfo": {"name": name, "version": env!("CARGO_PKG_VERSION")}})),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({"tools": tools.iter().map(|t| serde_json::to_value(&t.info).unwrap_or(Value::Null)).collect::<Vec<_>>()})),
        "tools/call" => {
            let tname = v.pointer("/params/name").and_then(|n| n.as_str()).unwrap_or("");
            let args = v.pointer("/params/arguments").cloned().unwrap_or(json!({}));
            match tools.iter().find(|t| t.info.name == tname) {
                Some(t) => match (t.run)(args) {
                    Ok(text) => Ok(json!({"content": [{"type": "text", "text": text}]})),
                    Err(e) => Ok(json!({"content": [{"type": "text", "text": e}], "isError": true})),
                },
                None => Err(format!("unknown tool {tname}")),
            }
        }
        _ => Err(format!("method not found: {method}")),
    };
    Some(match result {
        Ok(r) => json!({"jsonrpc": "2.0", "id": id, "result": r}),
        Err(e) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": e}}),
    })
}

/// Serves tools over stdio until stdin closes (newline-delimited JSON-RPC).
pub fn serve_stdio(name: &str, tools: Vec<ServedTool>) {
    let stdin = std::io::stdin();
    let mut out = std::io::stdout();
    for line in stdin.lock().lines().map_while(Result::ok) {
        let Ok(v) = serde_json::from_str::<Value>(line.trim()) else { continue };
        if let Some(reply) = handle(name, &tools, &v) {
            if write_line(&mut out, &reply).is_err() {
                break;
            }
        }
    }
}

/// Serves tools over MCP's streamable HTTP transport (JSON replies, no event stream) at
/// `http://<addr>/mcp`, one thread per connection, until the process ends. With a token,
/// every request must carry `Authorization: Bearer <token>`. Returns once listening.
pub fn serve_http(name: &str, addr: &str, token: Option<String>, tools: Vec<ServedTool>) -> Result<(), String> {
    let listener = std::net::TcpListener::bind(addr).map_err(|e| format!("cannot listen on {addr}: {e}"))?;
    let shared = Arc::new((name.to_string(), token, tools));
    std::thread::spawn(move || {
        for conn in listener.incoming().flatten() {
            let shared = shared.clone();
            std::thread::spawn(move || {
                let end = conn.try_clone().ok();
                let _ = http_connection(conn, &shared.0, shared.1.as_deref(), &shared.2);
                if let Some(c) = end {
                    close_connection(&c);
                }
            });
        }
    });
    Ok(())
}

fn http_connection(conn: std::net::TcpStream, name: &str, token: Option<&str>, tools: &[ServedTool]) -> std::io::Result<()> {
    use std::io::Read;
    let mut reader = BufReader::new(conn.try_clone()?);
    let mut out = conn;
    // keep-alive: several requests on one connection
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 {
            return Ok(());
        }
        let mut parts = line.split_whitespace();
        let (method, path) = (parts.next().unwrap_or("").to_string(), parts.next().unwrap_or("").to_string());
        let mut headers: HashMap<String, String> = HashMap::new();
        loop {
            let mut h = String::new();
            if reader.read_line(&mut h)? == 0 || h.trim().is_empty() {
                break;
            }
            if let Some((k, v)) = h.split_once(':') {
                headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
            }
        }
        let len: usize = headers.get("content-length").and_then(|l| l.parse().ok()).unwrap_or(0);
        let mut body = vec![0u8; len.min(16 << 20)];
        reader.read_exact(&mut body)?;
        let respond = |out: &mut std::net::TcpStream, status: &str, ctype: &str, body: &str| -> std::io::Result<()> {
            write!(out, "HTTP/1.1 {status}\r\nContent-Type: {ctype}\r\nContent-Length: {}\r\nMcp-Session-Id: tellushive\r\n\r\n{body}", body.len())?;
            out.flush()
        };
        if !path.trim_end_matches('/').ends_with("/mcp") {
            respond(&mut out, "404 Not Found", "text/plain", "MCP is served at /mcp")?;
            continue;
        }
        if let Some(t) = token {
            let ok = headers.get("authorization").is_some_and(|a| a.strip_prefix("Bearer ").is_some_and(|g| g.trim() == t));
            if !ok {
                respond(&mut out, "401 Unauthorized", "text/plain", "missing or wrong bearer token")?;
                continue;
            }
        }
        if method != "POST" {
            // no server-to-client event stream: requests get their answers in the reply
            respond(&mut out, "405 Method Not Allowed", "text/plain", "POST JSON-RPC to /mcp")?;
            continue;
        }
        let Ok(v) = serde_json::from_slice::<Value>(&body) else {
            respond(&mut out, "400 Bad Request", "text/plain", "body is not JSON")?;
            continue;
        };
        let replies: Vec<Value> = match &v {
            Value::Array(batch) => batch.iter().filter_map(|m| handle(name, tools, m)).collect(),
            m => handle(name, tools, m).into_iter().collect(),
        };
        match (v.is_array(), replies.len()) {
            (_, 0) => respond(&mut out, "202 Accepted", "text/plain", "")?,
            (false, _) => respond(&mut out, "200 OK", "application/json", &replies[0].to_string())?,
            (true, _) => respond(&mut out, "200 OK", "application/json", &Value::Array(replies).to_string())?,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_closed_connection_ends_although_another_handle_is_open() {
        use std::io::{Read, Write};
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            let (mut c, _) = l.accept().unwrap();
            // another holder of the same connection, as a plugin program was
            let other = c.try_clone().unwrap();
            c.write_all(b"reply").unwrap();
            close_connection(&c);
            drop(c);
            std::thread::sleep(std::time::Duration::from_secs(3));
            drop(other);
        });
        let mut client = std::net::TcpStream::connect(addr).unwrap();
        client.set_read_timeout(Some(std::time::Duration::from_secs(2))).unwrap();
        let mut got = String::new();
        let r = client.read_to_string(&mut got);
        assert!(r.is_ok(), "the client sees the end before the other handle goes: {r:?}");
        assert_eq!(got, "reply");
        server.join().unwrap();
    }

    #[test]
    fn parses_text_and_images() {
        let r = parse_call_result(&json!({"content":[{"type":"text","text":"a"},{"type":"image","data":"QQ==","mimeType":"image/png"},{"type":"text","text":"b"}],"isError":false}));
        assert_eq!(r.text, "a\nb");
        assert_eq!(r.images.len(), 1);
        assert!(!r.is_error);
    }

    /// A stdio server in a script: the shell one, or on Windows (no `sh`) the PowerShell one.
    fn script_server(name: &str, sh: &str, ps: &str) -> ServerConfig {
        let (command, args) = if cfg!(windows) {
            ("powershell", vec!["-NoProfile".to_string(), "-NonInteractive".into(), "-Command".into(), ps.into()])
        } else {
            ("sh", vec!["-c".to_string(), sh.into()])
        };
        ServerConfig { name: name.into(), command: command.into(), args, enabled: true, ..Default::default() }
    }

    /// Stop interrupts a long tool call: a server that goes on calculating and ignores the
    /// cancel notice is ended within a few seconds, not after its 30-minute timeout.
    #[test]
    fn stop_interrupts_a_long_call() {
        let script = r#"while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$line" in
    *initialize*) printf '{"jsonrpc":"2.0","id":%s,"result":{"serverInfo":{"name":"slow"},"capabilities":{}}}\n' "$id";;
    *tools/list*) printf '{"jsonrpc":"2.0","id":%s,"result":{"tools":[{"name":"calculate","description":"c","inputSchema":{"type":"object"}}]}}\n' "$id";;
    *tools/call*) sleep 120;;
  esac
done"#;
        let ps = r#"
while ($null -ne ($line = [Console]::In.ReadLine())) {
  $id = if ($line -match '"id":(\d+)') { $Matches[1] } else { '' }
  if ($line -like '*initialize*') { [Console]::Out.WriteLine('{"jsonrpc":"2.0","id":' + $id + ',"result":{"serverInfo":{"name":"slow"},"capabilities":{}}}') }
  elseif ($line -like '*tools/list*') { [Console]::Out.WriteLine('{"jsonrpc":"2.0","id":' + $id + ',"result":{"tools":[{"name":"calculate","description":"c","inputSchema":{"type":"object"}}]}}') }
  elseif ($line -like '*tools/call*') { Start-Sleep -Seconds 120 }
  [Console]::Out.Flush()
}"#;
        let cfg = ServerConfig { timeout_s: 1800, ..script_server("slow", script, ps) };
        let c = Client::connect(&cfg).unwrap();
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let s2 = stop.clone();
        std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(500));
            s2.store(true, Ordering::Relaxed);
        });
        let t0 = Instant::now();
        let e = c.call_until("calculate", json!({}), Some(&stop)).unwrap_err();
        assert_eq!(e, "cancelled");
        assert!(t0.elapsed() < Duration::from_secs(6), "took {:?}", t0.elapsed());
        assert!(!c.is_alive(), "a server that ignores the cancel notice is ended");
    }

    /// The HTTP server answers our own HTTP client, and turns away a request without the token.
    #[test]
    fn http_round_trip() {
        let tools = vec![ServedTool { info: ToolInfo { name: "echo".into(), description: "e".into(), input_schema: json!({"type":"object"}) }, run: Box::new(|a| Ok(format!("pong {}", a["x"]))) }];
        serve_http("th", "127.0.0.1:18795", Some("secret".into()), tools).unwrap();
        let mut headers = HashMap::new();
        headers.insert("Authorization".to_string(), "Bearer secret".to_string());
        let cfg = ServerConfig { name: "th".into(), url: "http://127.0.0.1:18795/mcp".into(), headers, enabled: true, ..Default::default() };
        let c = Client::connect(&cfg).unwrap();
        assert_eq!(c.tools[0].name, "echo");
        assert_eq!(c.call("echo", json!({"x": 1})).unwrap().text, "pong 1");
        let bad = ServerConfig { headers: HashMap::new(), ..cfg };
        assert!(Client::connect(&bad).is_err());
    }

    /// Talks to a tiny shell-script server to prove the stdio framing.
    #[test]
    fn stdio_round_trip() {
        let script = r#"while IFS= read -r line; do
  id=$(printf '%s' "$line" | sed -n 's/.*"id":\([0-9]*\).*/\1/p')
  case "$line" in
    *initialize*) printf '{"jsonrpc":"2.0","id":%s,"result":{"serverInfo":{"name":"fake"},"capabilities":{}}}\n' "$id";;
    *tools/list*) printf '{"jsonrpc":"2.0","id":%s,"result":{"tools":[{"name":"echo","description":"e","inputSchema":{"type":"object"}}]}}\n' "$id";;
    *tools/call*) printf '{"jsonrpc":"2.0","id":%s,"result":{"content":[{"type":"text","text":"pong"}]}}\n' "$id";;
  esac
done"#;
        let ps = r#"
while ($null -ne ($line = [Console]::In.ReadLine())) {
  $id = if ($line -match '"id":(\d+)') { $Matches[1] } else { '' }
  if ($line -like '*initialize*') { [Console]::Out.WriteLine('{"jsonrpc":"2.0","id":' + $id + ',"result":{"serverInfo":{"name":"fake"},"capabilities":{}}}') }
  elseif ($line -like '*tools/list*') { [Console]::Out.WriteLine('{"jsonrpc":"2.0","id":' + $id + ',"result":{"tools":[{"name":"echo","description":"e","inputSchema":{"type":"object"}}]}}') }
  elseif ($line -like '*tools/call*') { [Console]::Out.WriteLine('{"jsonrpc":"2.0","id":' + $id + ',"result":{"content":[{"type":"text","text":"pong"}]}}') }
  [Console]::Out.Flush()
}"#;
        let cfg = script_server("fake", script, ps);
        let c = Client::connect(&cfg).unwrap();
        assert_eq!(c.server_name, "fake");
        assert_eq!(c.tools[0].name, "echo");
        assert_eq!(c.call("echo", json!({})).unwrap().text, "pong");
    }
}
