// on Windows the window opens without a console; `run` and `plugins` attach to the terminal
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! TellusHive: an AI design team for civil engineers.
//!
//! ```text
//! tellushive                               the window
//! tellushive --mcp [--project DIR]         this program's tools as an MCP server (stdio)
//! tellushive run --project DIR "message"   one coordinator turn in the terminal
//! tellushive serve [--port 8796]           the bots for the iPhone app (HTTP, no window)
//! tellushive scan [--apply]                find model providers and coding agents here
//! ```

mod app;
mod bots;
mod bridge;
mod chat;
mod chrome;
mod icons;
mod latex;
mod markdown;
mod plugins;
mod qa;
mod server;
mod settings_view;
mod standards;
mod team;
mod theme;
mod view3d;
mod viewer;
mod files;
mod pdfview;

use std::path::PathBuf;
use std::sync::Arc;

/// `tellushive --help`.
const USAGE: &str = concat!(
    "TellusHive ",
    env!("CARGO_PKG_VERSION"),
    ": an AI design team for civil engineers\n\n",
    "usage:\n",
    "  tellushive                               the window\n",
    "  tellushive --mcp [--project DIR]         this program's tools as an MCP server (stdio)\n",
    "  tellushive run --project DIR \"message\"   one coordinator turn in the terminal\n",
    "  tellushive serve [--port 8796]           the bots for the iPhone app (HTTP, no window)\n",
    "  tellushive scan [--apply]                find model providers and coding agents here\n",
    "  tellushive plugins [--project DIR]       the engine's plugins and tools\n",
    "  tellushive --help                        this help\n\n",
    "TELLUSHIVE_HOME=DIR keeps the settings, bots and standards in DIR instead of the usual data folder."
);

fn arg_value(args: &[String], key: &str) -> Option<String> {
    args.iter().position(|a| a == key).and_then(|i| args.get(i + 1)).cloned()
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    #[cfg(windows)]
    if matches!(args.get(1).map(String::as_str), Some("run" | "serve" | "plugins" | "scan" | "--help" | "-h" | "help")) {
        // SAFETY: plain Win32 call with a constant argument
        unsafe {
            windows_sys::Win32::System::Console::AttachConsole(windows_sys::Win32::System::Console::ATTACH_PARENT_PROCESS);
        }
    }
    if matches!(args.get(1).map(String::as_str), Some("--help" | "-h" | "help")) {
        println!("{USAGE}");
        return;
    }
    // the folders of the earlier name (AgenticDesign) move to TellusHive once
    for line in th_harness::config::migrate_legacy() {
        eprintln!("tellushive: {line}");
    }
    if args.iter().any(|a| a == "--mcp") {
        let dir = arg_value(&args, "--project").map(PathBuf::from).unwrap_or_else(|| std::env::current_dir().unwrap_or_default());
        let opt = th_harness::ServeOptions {
            agent: arg_value(&args, "--agent"),
            session: arg_value(&args, "--session"),
            parent: arg_value(&args, "--parent"),
            depth: arg_value(&args, "--depth").and_then(|d| d.parse().ok()).unwrap_or(0),
            team_file: arg_value(&args, "--team-file").map(PathBuf::from),
        };
        if let Err(e) = th_harness::serve_mcp_with(&dir, &opt) {
            eprintln!("tellushive --mcp: {e}");
            std::process::exit(1);
        }
        return;
    }
    if args.get(1).map(String::as_str) == Some("run") {
        std::process::exit(run_headless(&args));
    }
    if args.get(1).map(String::as_str) == Some("serve") {
        std::process::exit(server::run(&args));
    }
    if args.get(1).map(String::as_str) == Some("scan") {
        std::process::exit(run_scan(&args));
    }
    if args.get(1).map(String::as_str) == Some("plugins") {
        std::process::exit(dump_plugins(&args));
    }
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default().with_title("TellusHive: an AI design team for civil engineers").with_inner_size([1500.0, 920.0]).with_min_inner_size([960.0, 600.0]).with_drag_and_drop(true).with_icon(app_icon_data()),
        ..Default::default()
    };
    let r = eframe::run_native(
        "TellusHive",
        options,
        Box::new(|cc| match app::App::new(cc) {
            Ok(a) => Ok(Box::new(a) as Box<dyn eframe::App>),
            Err(e) => Err(e.into()),
        }),
    );
    if let Err(e) = r {
        eprintln!("{e}");
        std::process::exit(1);
    }
}

/// Lists the providers and coding agents found on this computer; `--apply` connects them
/// (the window does the same on its first start). Keys are never printed.
fn run_scan(args: &[String]) -> i32 {
    use th_harness::scan::{Kind, State};
    let env = th_harness::scan::load_login_env();
    let mut s = th_harness::Settings::load();
    let mut r = th_harness::scan::scan(&s);
    println!("login environment: {env}\n");
    for (kind, title) in [(Kind::Cloud, "Cloud providers"), (Kind::Local, "Model servers on this computer"), (Kind::Agent, "Coding agents")] {
        println!("{title}");
        for f in r.findings.iter().filter(|f| f.kind == kind) {
            let what = match &f.state {
                State::Ready if kind == Kind::Agent && f.signed_in => format!("signed in{}", if f.detail.is_empty() { String::new() } else { format!(": {}", f.detail) }),
                State::Ready if kind == Kind::Agent => "installed, not signed in".into(),
                State::Ready => format!("connected, {} models", f.models.len()),
                State::Rejected(e) => format!("REJECTED: {e}"),
                State::Missing => "-".into(),
            };
            println!("  {:<18} {:<40} {}", f.label, what, f.source);
        }
        println!();
    }
    println!("MCP servers in other programs");
    for f in &r.mcp {
        let kind = if f.server.is_http() { "HTTP" } else { "program" };
        println!("  {:<18} {:<16} {:<8} {}", f.server.name, f.from, kind, if f.note.is_empty() { "ready".to_string() } else { f.note.clone() });
    }
    println!();
    if args.iter().any(|a| a == "--apply") {
        th_harness::scan::apply(&mut s, &mut r);
        if let Err(e) = s.save() {
            eprintln!("could not save the settings: {e}");
            return 1;
        }
        println!("{}", if r.applied.is_empty() { "Nothing to change.".to_string() } else { format!("Connected:\n  {}", r.applied.join("\n  ")) });
        match s.provider(&s.default_provider) {
            // a coding agent runs its own model; the model field is not used
            Some(p) if p.is_cli() => println!("Default model: {}", p.name),
            _ => println!("Default model: {} {}", s.default_provider, s.default_model),
        }
    } else {
        println!("Run `tellushive scan --apply` to connect these (the window does it on its first start).");
    }
    0
}

/// Prints the harness plugin tree with each plugin's state (DeepSeek Harness `--dump-config`).
fn dump_plugins(args: &[String]) -> i32 {
    let settings = th_harness::Settings::load();
    let project = match arg_value(args, "--project") {
        Some(d) => th_harness::Project::open_or_create(&PathBuf::from(d)),
        None => app::default_project(&settings),
    };
    let (Ok(project), Ok(library)) = (project, th_kb::Library::open(&th_kb::Library::default_root())) else {
        eprintln!("could not open the project or the standards library");
        return 1;
    };
    let team = th_harness::TeamSpec::load(&project.info.team);
    let engine = th_harness::Engine::new(settings, team, project, Arc::new(library), Arc::new(th_harness::Plugins::default()));
    print!("{}", engine.dump_plugins());
    let tools = engine.hive.tools().names();
    println!("\n{} registered tools: {}", tools.len(), tools.join(", "));
    0
}

/// One turn in the terminal: prints every event as it happens, keeps the conversation.
fn run_headless(args: &[String]) -> i32 {
    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("usage: tellushive run [--project DIR] \"message\"\n\nSends one message to the project's coordinator and continues its conversation.");
        return 0;
    }
    let settings = th_harness::Settings::load();
    let msg = args.iter().skip(2).filter(|a| !a.starts_with("--")).filter(|a| Some(*a) != arg_value(args, "--project").as_ref()).cloned().collect::<Vec<_>>().join(" ");
    if msg.trim().is_empty() {
        eprintln!("tellushive run: no message given (usage: tellushive run [--project DIR] \"message\")");
        return 2;
    }
    let project = match arg_value(args, "--project") {
        Some(d) => th_harness::Project::open_or_create(&PathBuf::from(d)),
        None => app::default_project(&settings),
    };
    let project = match project {
        Ok(p) => p,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let library = match th_kb::Library::open(&th_kb::Library::default_root()) {
        Ok(l) => Arc::new(l),
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let team = th_harness::TeamSpec::load(&project.info.team);
    let dir = project.dir.clone();
    let engine = th_harness::Engine::new(settings, team, project, library, Arc::new(th_harness::Plugins::default()));
    // the same conversation as the window's for this project's team
    engine.use_team_chat();
    let chat_file = th_harness::engine::team_chat_file(&engine.domain.team().name);
    let mut saved = chat::ChatView::load_file(&dir, &chat_file);
    let (tx, rx) = std::sync::mpsc::channel();
    let printer = std::thread::spawn(move || {
        use th_harness::Event::*;
        let mut usage = chat::UsageReport::default();
        for e in rx {
            match e {
                AgentStart { agent, depth, task, .. } => println!("{}▶ {agent}: {}", "  ".repeat(depth), task.lines().next().unwrap_or("")),
                Text { agent, text, .. } => println!("[{agent}] {text}"),
                ToolCall { agent, tool, args, .. } => println!("  · {agent} → {tool} {}", args.chars().take(200).collect::<String>()),
                ToolResult { tool, ok, text, .. } => println!("    {} {tool}: {}", if ok { "ok" } else { "ERR" }, text.lines().next().unwrap_or("").chars().take(160).collect::<String>()),
                Artifact { path, .. } => println!("  ⇒ {}", path.display()),
                Model { plugin, path, .. } => println!("  ⇒ {} model saved: {}", th_harness::live::program_name(&plugin), path.display()),
                Error { agent, text, .. } => eprintln!("  ! {agent}: {text}"),
                Usage { agent, model, prompt, completion, .. } => {
                    usage.add(&agent, &model, prompt, completion);
                    let (_, p, c) = usage.totals();
                    println!("    tokens: {agent} +{} in, +{} out (task so far {})", chat::fmt_tokens(prompt), chat::fmt_tokens(completion), chat::fmt_tokens(p + c));
                }
                Thinking { .. } | Stream { .. } | AgentDone { .. } | Finished { .. } => {}
            }
        }
        usage
    });
    let started = std::time::Instant::now();
    let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let r = engine.send(th_harness::UserInput { text: msg, attachments: vec![] }, &tx, &cancel);
    drop(tx);
    let mut usage = printer.join().unwrap_or_default();
    usage.seconds = started.elapsed().as_secs();
    usage.outcome = if r.is_ok() { "finished".into() } else { "failed".into() };
    let (_, up, uc) = usage.totals();
    saved.tokens.0 += up;
    saved.tokens.1 += uc;
    if usage.totals().0 > 0 {
        println!("\nToken use ({} in {}:{:02})\n{}", usage.outcome, usage.seconds / 60, usage.seconds % 60, usage.table());
        saved.entries.push(chat::Entry::Usage { report: usage });
    }
    if let Ok(s) = serde_json::to_string(&saved) {
        let _ = std::fs::write(dir.join(&chat_file), s);
    }
    match r {
        Ok(_) => 0,
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}

/// The window and Dock icon (the same picture as the app's mark in the top bar).
fn app_icon_data() -> Arc<eframe::egui::IconData> {
    let img = image::load_from_memory(include_bytes!("../assets/app_icon.png")).expect("app icon is a valid PNG").to_rgba8();
    let (width, height) = img.dimensions();
    Arc::new(eframe::egui::IconData { rgba: img.into_raw(), width, height })
}
