//! Finds the MCP servers other agent programs on this computer already use, and the
//! engineering programs TellusHive knows, so a new user starts with their plugins in place.
//!
//! Read (never written): Claude Code (`~/.claude.json`, user scope), Claude Desktop
//! (`claude_desktop_config.json`), Cursor (`~/.cursor/mcp.json`), Windsurf, Gemini CLI
//! (`~/.gemini/settings.json`), Antigravity (`~/.gemini/config/mcp_config.json` for the agy
//! CLI, `~/.gemini/antigravity/mcp_config.json` for the editor), VS Code (user `mcp.json`),
//! opencode (`opencode.json[c]`, its own `mcp` format) and Codex (`~/.codex/config.toml`,
//! `[mcp_servers.<name>]`), at their macOS and Windows locations.
//!
//! A program server is switched on only when its program is found; an HTTP server is added
//! switched off, because most hosted servers want a browser sign-in (OAuth) that the other
//! program did and TellusHive cannot reuse. TellusHive's own server is never imported.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde_json::Value;
use th_mcp::ServerConfig;

/// One server found in another program's settings.
#[derive(Debug, Clone)]
pub struct McpFinding {
    pub server: ServerConfig,
    /// "Claude Code", "Cursor", …
    pub from: String,
    /// Why it is added switched off, if it is.
    pub note: String,
}

/// One server in the `mcpServers` style that Claude Desktop, Claude Code and Cursor use.
pub fn server_from_json(name: &str, v: &Value, notes: &mut Vec<String>) -> Result<ServerConfig, String> {
    let o = v.as_object().ok_or_else(|| format!("{name}: expected an object with \"command\" or \"url\""))?;
    let text = |k: &str| o.get(k).and_then(|x| x.as_str()).unwrap_or("").trim().to_string();
    let map = |k: &str| -> HashMap<String, String> { o.get(k).and_then(|x| x.as_object()).map(|m| m.iter().map(|(k, v)| (k.clone(), v.as_str().map(String::from).unwrap_or_else(|| v.to_string()))).collect()).unwrap_or_default() };
    let args: Vec<String> = match o.get("args") {
        None => vec![],
        Some(Value::Array(a)) => a.iter().map(|x| x.as_str().map(String::from).unwrap_or_else(|| x.to_string())).collect(),
        Some(_) => return Err(format!("{name}: \"args\" must be a list of strings")),
    };
    // Gemini CLI writes httpUrl for streamable HTTP
    let (command, url) = (text("command"), [text("url"), text("httpUrl"), text("serverUrl")].into_iter().find(|u| !u.is_empty()).unwrap_or_default());
    if command.is_empty() && url.is_empty() {
        return Err(format!("{name}: give \"command\" (a program) or \"url\" (an HTTP endpoint)"));
    }
    let kind = text("type").to_ascii_lowercase();
    if kind == "sse" {
        notes.push(format!("{name} is an SSE server; TellusHive speaks MCP's streamable HTTP, so it connects only if the server answers that too"));
    }
    let disabled = o.get("disabled").and_then(|x| x.as_bool()).unwrap_or(false) || o.get("enabled").and_then(|x| x.as_bool()) == Some(false);
    let timeout_s = o.get("timeout").and_then(|x| x.as_u64()).map(|t| if t > 10_000 { t / 1000 } else { t }).unwrap_or(600);
    Ok(ServerConfig {
        name: name.trim().to_string(),
        description: text("description"),
        command: if url.is_empty() || kind == "stdio" { command } else { String::new() },
        args,
        env: map("env"),
        cwd: text("cwd"),
        url,
        headers: map("headers"),
        enabled: !disabled,
        timeout_s: timeout_s.max(5),
    })
}

/// opencode's own format: `{"type": "local", "command": ["npx", "-y", "x"], "environment":
/// {...}}` or `{"type": "remote", "url": ..., "headers": {...}}`.
fn server_from_opencode(name: &str, v: &Value) -> Option<ServerConfig> {
    let o = v.as_object()?;
    let map = |k: &str| -> HashMap<String, String> { o.get(k).and_then(|x| x.as_object()).map(|m| m.iter().filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string()))).collect()).unwrap_or_default() };
    let enabled = o.get("enabled").and_then(|x| x.as_bool()).unwrap_or(true);
    match o.get("type").and_then(|t| t.as_str()).unwrap_or("local") {
        "remote" => Some(ServerConfig { name: name.into(), url: o.get("url")?.as_str()?.into(), headers: map("headers"), enabled, timeout_s: 600, ..Default::default() }),
        _ => {
            let parts: Vec<String> = match o.get("command")? {
                Value::Array(a) => a.iter().filter_map(|x| x.as_str().map(String::from)).collect(),
                Value::String(s) => vec![s.clone()],
                _ => return None,
            };
            let (cmd, args) = parts.split_first()?;
            Some(ServerConfig { name: name.into(), command: cmd.clone(), args: args.to_vec(), env: map("environment"), enabled, timeout_s: 600, ..Default::default() })
        }
    }
}

/// Codex: `[mcp_servers.<name>]` with command, args, env, or url (streamable HTTP).
fn servers_from_codex(text: &str) -> Vec<ServerConfig> {
    let Ok(v) = text.parse::<toml::Table>() else { return vec![] };
    let Some(t) = v.get("mcp_servers").and_then(|m| m.as_table()) else { return vec![] };
    let mut out = vec![];
    for (name, s) in t {
        let Some(s) = s.as_table() else { continue };
        let st = |k: &str| s.get(k).and_then(|x| x.as_str()).unwrap_or("").to_string();
        let list = |k: &str| s.get(k).and_then(|x| x.as_array()).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
        let map = |k: &str| s.get(k).and_then(|x| x.as_table()).map(|m| m.iter().filter_map(|(k, v)| v.as_str().map(|s| (k.clone(), s.to_string()))).collect()).unwrap_or_default();
        let (command, url) = (st("command"), st("url"));
        if command.is_empty() && url.is_empty() {
            continue;
        }
        let timeout_s = s.get("tool_timeout_sec").and_then(|x| x.as_integer()).map(|t| t.max(5) as u64).unwrap_or(600);
        out.push(ServerConfig { name: name.clone(), command, args: list("args"), env: map("env"), url, headers: map("http_headers"), enabled: s.get("enabled").and_then(|x| x.as_bool()).unwrap_or(true), timeout_s, ..Default::default() });
    }
    out
}

/// `{"mcpServers": {...}}`, `{"servers": {...}}` (VS Code) or a bare map, as servers.
fn servers_from_json_map(v: &Value) -> Vec<ServerConfig> {
    let Some(map) = v.get("mcpServers").or_else(|| v.get("servers")).and_then(|m| m.as_object()) else { return vec![] };
    let mut notes = vec![];
    map.iter().filter_map(|(k, v)| server_from_json(k, v, &mut notes).ok()).collect()
}

/// JSON with `//` and `/* */` comments and trailing commas (opencode.jsonc, VS Code).
fn strip_jsonc(s: &str) -> String {
    let (mut out, mut chars, mut in_str) = (String::with_capacity(s.len()), s.chars().peekable(), false);
    while let Some(c) = chars.next() {
        if in_str {
            out.push(c);
            if c == '\\' {
                if let Some(n) = chars.next() {
                    out.push(n);
                }
            } else if c == '"' {
                in_str = false;
            }
            continue;
        }
        match (c, chars.peek()) {
            ('"', _) => {
                in_str = true;
                out.push(c);
            }
            ('/', Some('/')) => {
                for n in chars.by_ref() {
                    if n == '\n' {
                        out.push('\n');
                        break;
                    }
                }
            }
            ('/', Some('*')) => {
                chars.next();
                let mut prev = ' ';
                for n in chars.by_ref() {
                    if prev == '*' && n == '/' {
                        break;
                    }
                    prev = n;
                }
            }
            _ => out.push(c),
        }
    }
    // trailing commas before } or ]
    let mut cleaned = String::with_capacity(out.len());
    let b: Vec<char> = out.chars().collect();
    let mut in_str = false;
    for i in 0..b.len() {
        let c = b[i];
        if c == '"' && (i == 0 || b[i - 1] != '\\') {
            in_str = !in_str;
        }
        if !in_str && c == ',' {
            let next = b[i + 1..].iter().find(|x| !x.is_whitespace());
            if matches!(next, Some('}') | Some(']')) {
                continue;
            }
        }
        cleaned.push(c);
    }
    cleaned
}

fn read_json(p: &Path) -> Option<Value> {
    let s = std::fs::read_to_string(p).ok()?;
    serde_json::from_str(&s).ok().or_else(|| serde_json::from_str(&strip_jsonc(&s)).ok())
}

/// The settings files of the other programs, for this operating system.
fn sources() -> Vec<(&'static str, PathBuf, &'static str)> {
    let home = dirs::home_dir().unwrap_or_default();
    // %APPDATA% on Windows, ~/Library/Application Support on macOS, ~/.config on Linux
    let app = dirs::config_dir().unwrap_or_else(|| home.join(".config"));
    let claude_home = std::env::var_os("CLAUDE_CONFIG_DIR").map(PathBuf::from).unwrap_or_else(|| home.clone());
    let codex_home = std::env::var_os("CODEX_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".codex"));
    let xdg = std::env::var_os("XDG_CONFIG_HOME").map(PathBuf::from).unwrap_or_else(|| home.join(".config"));
    vec![
        ("Claude Code", claude_home.join(".claude.json"), "json"),
        ("Claude Desktop", app.join("Claude").join("claude_desktop_config.json"), "json"),
        ("Cursor", home.join(".cursor").join("mcp.json"), "json"),
        ("Windsurf", home.join(".codeium").join("windsurf").join("mcp_config.json"), "json"),
        ("Gemini CLI", home.join(".gemini").join("settings.json"), "json"),
        ("Antigravity", home.join(".gemini").join("config").join("mcp_config.json"), "json"),
        ("Antigravity", home.join(".gemini").join("antigravity").join("mcp_config.json"), "json"),
        ("VS Code", app.join("Code").join("User").join("mcp.json"), "json"),
        ("opencode", xdg.join("opencode").join("opencode.json"), "opencode"),
        ("opencode", xdg.join("opencode").join("opencode.jsonc"), "opencode"),
        ("Codex", codex_home.join("config.toml"), "codex"),
    ]
}

/// Whether a server is TellusHive itself (its `--mcp` mode or the window's bridge).
fn is_ourselves(s: &ServerConfig) -> bool {
    let cmd = s.command.to_ascii_lowercase();
    cmd.contains("tellushive") || s.url.contains(":8795/") || s.name.eq_ignore_ascii_case("tellushive")
}

/// A program server's program, found as written or on PATH (npx, uvx, node, docker …).
fn command_found(cmd: &str) -> bool {
    let p = Path::new(cmd);
    if p.is_absolute() {
        return p.is_file();
    }
    crate::external::find_program(cmd, "").is_some()
}

/// Every MCP server the other programs use, first source wins for a name, without
/// TellusHive's own. Program servers whose program is missing and HTTP servers come switched
/// off, with the reason in `note`.
pub fn scan_mcp() -> Vec<McpFinding> {
    let mut out: Vec<McpFinding> = vec![];
    for (from, path, kind) in sources() {
        let servers: Vec<ServerConfig> = match kind {
            "codex" => std::fs::read_to_string(&path).map(|t| servers_from_codex(&t)).unwrap_or_default(),
            "opencode" => read_json(&path).and_then(|v| v.get("mcp").and_then(|m| m.as_object()).map(|m| m.iter().filter_map(|(k, v)| server_from_opencode(k, v)).collect())).unwrap_or_default(),
            _ => read_json(&path).map(|v| servers_from_json_map(&v)).unwrap_or_default(),
        };
        for mut s in servers {
            // a plugin name has no spaces and no double underscore (tools are <plugin>__<tool>)
            s.name = s.name.trim().replace(char::is_whitespace, "-");
            while s.name.contains("__") {
                s.name = s.name.replace("__", "_");
            }
            if s.name.is_empty() || is_ourselves(&s) || out.iter().any(|f| f.server.name == s.name) {
                continue;
            }
            let note = if s.is_http() {
                "HTTP server: switch it on if it needs no browser sign-in (or add its token as a header)".to_string()
            } else if !command_found(&s.command) {
                format!("program '{}' not found on this computer", s.command)
            } else if !s.enabled {
                format!("switched off in {from}")
            } else {
                String::new()
            };
            s.enabled = note.is_empty();
            if s.description.is_empty() {
                s.description = format!("Imported from {from}.");
            }
            out.push(McpFinding { server: s, from: from.into(), note });
        }
    }
    out
}

/// The same program under another name ("tellus-lem" in Claude Code is TellusHive's
/// "telluslem"): same command file, or same URL.
fn same_server(a: &ServerConfig, b: &ServerConfig) -> bool {
    let key = |n: &str| n.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
    if key(&a.name) == key(&b.name) {
        return true;
    }
    if !a.command.is_empty() && !b.command.is_empty() {
        let canon = |c: &str| std::fs::canonicalize(c).unwrap_or_else(|_| PathBuf::from(c));
        return canon(&a.command) == canon(&b.command) && a.args == b.args;
    }
    !a.url.is_empty() && a.url.trim_end_matches('/') == b.url.trim_end_matches('/')
}

/// Adds the known engineering programs (found since or moved) and the imported servers
/// that are new to the list. Returns lines saying what was added.
pub fn apply_mcp(list: &mut Vec<ServerConfig>, found: &[McpFinding]) -> Vec<String> {
    let mut done = vec![];
    for d in crate::config::default_plugins() {
        match list.iter().position(|p| p.name == d.name) {
            Some(i) => {
                let p = &mut list[i];
                if !Path::new(&p.command).exists() && Path::new(&d.command).exists() {
                    p.command = d.command.clone();
                    p.enabled = true;
                    done.push(format!("{}: program found at {}", d.name, d.command));
                }
            }
            None => {
                if d.enabled {
                    done.push(format!("added {} (installed program)", d.name));
                }
                list.push(d);
            }
        }
    }
    done.extend(apply_mcp_found(list, found));
    done
}

/// Adds the imported servers that are new to the list, and gives a plugin whose program is
/// missing the program another program found.
fn apply_mcp_found(list: &mut Vec<ServerConfig>, found: &[McpFinding]) -> Vec<String> {
    let mut done = vec![];
    for f in found {
        if let Some(p) = list.iter_mut().find(|p| p.name == f.server.name || same_server(p, &f.server)) {
            // a plugin whose program is not where TellusHive looked, but another program
            // knows where it is (CADCraft installed in a folder of its own)
            let missing = !p.is_http() && !command_found(&p.command);
            if missing && f.server.enabled && !f.server.is_http() {
                p.command = f.server.command.clone();
                p.args = f.server.args.clone();
                if p.env.is_empty() {
                    p.env = f.server.env.clone();
                }
                p.enabled = true;
                done.push(format!("{}: program found at {} (from {})", p.name, p.command, f.from));
            }
            continue;
        }
        done.push(format!("added {} from {}{}", f.server.name, f.from, if f.server.enabled { String::new() } else { " (switched off)".into() }));
        list.push(f.server.clone());
    }
    done
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codex_toml() {
        let t = "model = \"o3\"\n[mcp_servers.files]\ncommand = \"npx\"\nargs = [\"-y\", \"@modelcontextprotocol/server-filesystem\"]\n[mcp_servers.files.env]\nROOT = \"/tmp\"\n[mcp_servers.web]\nurl = \"https://x/mcp\"\n";
        let s = servers_from_codex(t);
        assert_eq!(s.len(), 2);
        let f = s.iter().find(|x| x.name == "files").unwrap();
        assert_eq!((f.command.as_str(), f.args.len(), f.env.get("ROOT").map(String::as_str)), ("npx", 2, Some("/tmp")));
        assert!(s.iter().find(|x| x.name == "web").unwrap().is_http());
    }

    #[test]
    fn opencode_jsonc() {
        let t = "{\n // comment\n \"mcp\": {\n  \"fs\": {\"type\": \"local\", \"command\": [\"npx\", \"-y\", \"fs\"], \"environment\": {\"A\": \"1\"},},\n  \"r\": {\"type\": \"remote\", \"url\": \"https://a/b\" /* x */}\n }\n}";
        let v: Value = serde_json::from_str(&strip_jsonc(t)).unwrap();
        let m = v["mcp"].as_object().unwrap();
        let fs = server_from_opencode("fs", &m["fs"]).unwrap();
        assert_eq!((fs.command.as_str(), fs.args.clone(), fs.env.get("A").cloned()), ("npx", vec!["-y".to_string(), "fs".to_string()], Some("1".into())));
        assert!(server_from_opencode("r", &m["r"]).unwrap().is_http());
    }

    #[test]
    fn strips_comments_not_urls() {
        let v: Value = serde_json::from_str(&strip_jsonc("{\"u\": \"http://a//b\", // c\n \"k\": [1,2,],}")).unwrap();
        assert_eq!(v["u"], "http://a//b");
        assert_eq!(v["k"].as_array().unwrap().len(), 2);
    }

    #[test]
    fn gemini_http_url_and_ourselves() {
        let mut n = vec![];
        let s = server_from_json("g", &serde_json::json!({"httpUrl": "https://g/mcp"}), &mut n).unwrap();
        assert!(s.is_http());
        let me = ServerConfig { name: "x".into(), command: "/Applications/TellusHive.app/Contents/MacOS/tellushive".into(), ..Default::default() };
        assert!(is_ourselves(&me));
    }

    #[test]
    fn an_import_supplies_the_program_a_plugin_is_missing() {
        let dir = std::env::temp_dir().join(format!("th_mcp_import_{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let real = dir.join("cadcraft-cli.exe");
        std::fs::write(&real, "").unwrap();
        let real = real.display().to_string();
        let gone = dir.join("not-installed").join("cadcraft.exe").display().to_string();
        let found = |name: &str, cmd: &str| McpFinding { server: ServerConfig { name: name.into(), command: cmd.into(), args: vec!["mcp".into()], enabled: true, ..Default::default() }, from: "Antigravity".into(), note: String::new() };

        // missing where TellusHive looked: the other program's path is taken and switched on
        let mut list = vec![ServerConfig { name: "cadcraft".into(), command: gone.clone(), args: vec!["--mcp".into()], enabled: false, ..Default::default() }];
        let done = apply_mcp_found(&mut list, &[found("cadcraft", &real)]);
        assert_eq!((list[0].command.as_str(), list[0].args.clone(), list[0].enabled), (real.as_str(), vec!["mcp".to_string()], true));
        assert!(done[0].contains("from Antigravity"), "{done:?}");

        // a plugin whose program is there is left as the engineer set it
        let mut list = vec![ServerConfig { name: "cadcraft".into(), command: real.clone(), args: vec!["--mcp".into()], enabled: false, ..Default::default() }];
        assert!(apply_mcp_found(&mut list, &[found("cadcraft", &gone)]).is_empty());
        assert_eq!((list[0].args.clone(), list[0].enabled), (vec!["--mcp".to_string()], false));

        // an import whose program is missing too does not replace anything
        let mut list = vec![ServerConfig { name: "cadcraft".into(), command: gone.clone(), enabled: false, ..Default::default() }];
        let mut off = found("cadcraft", &gone);
        off.server.enabled = false;
        assert!(apply_mcp_found(&mut list, &[off]).is_empty());
        assert_eq!(list[0].command, gone);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn antigravity_is_a_source() {
        let s = sources();
        assert!(s.iter().any(|(from, p, _)| *from == "Antigravity" && p.ends_with(std::path::Path::new(".gemini").join("config").join("mcp_config.json"))));
    }

    #[test]
    fn apply_skips_the_same_program_under_another_name() {
        let mut list = vec![ServerConfig { name: "telluslem".into(), command: "/bin/ls".into(), args: vec!["--mcp".into()], enabled: true, ..Default::default() }];
        let f = McpFinding { server: ServerConfig { name: "tellus-lem".into(), command: "/bin/cat".into(), args: vec!["--mcp".into()], enabled: true, ..Default::default() }, from: "Claude Code".into(), note: String::new() };
        let g = McpFinding { server: ServerConfig { name: "zotero".into(), command: "/bin/ls".into(), enabled: true, ..Default::default() }, from: "Claude Code".into(), note: String::new() };
        apply_mcp(&mut list, &[f, g]);
        assert!(!list.iter().any(|p| p.name == "tellus-lem"));
        assert!(list.iter().any(|p| p.name == "zotero"));
    }
}
