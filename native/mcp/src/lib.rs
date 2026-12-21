//! Optional AI connection (MCP): an AI program on this computer (Claude Desktop, Claude Code, Codex CLI, ...)
//! reads the player's build and lets Path of Building calculate items.
//!
//! The AI program starts it itself as `companion.exe --mcp`; the app does not need to be open. Only standard
//! input and output, no network port. It never sends anything to the game, and it answers only while "AI
//! connection" is on in the app's settings.
mod prices;
mod protocol;
mod server;
mod summary;

use base::http::Web;
use protocol::{call, handle_message, Reply, ServerInfo, Tool};
use serde_json::Value;
use server::{tools, Lazy, Server};
use std::{
    io::{BufRead, Write},
    panic::{catch_unwind, AssertUnwindSafe},
    sync::{mpsc, Arc, LazyLock, Mutex},
    thread,
};

static INFO: ServerInfo = ServerInfo {
    name: "poe2-build-companion",
    version: env!("CARGO_PKG_VERSION"),
    instructions: Some(
        "Access to the player's Path of Exile 2 build from PoE2 Build Companion. All numbers are calculated by Path of Building. \
         Only set_target_build, equip_item and use_build change something – and only in the app, never in the game. \
         Nothing is sent to the game or the trade site; buying stays manual. The first call starts Path of Building and takes a few seconds.",
    ),
};

static TOOLS: LazyLock<Vec<Tool<Server>>> = LazyLock::new(tools);

/// Standard output belongs to the protocol, so messages go to standard error. The AI program may have closed it.
pub(crate) fn log(text: &str) {
    let _ = writeln!(std::io::stderr(), "[build-companion-mcp] {text}");
}

/// The user's Documents folder, where Path of Building keeps its builds.
pub(crate) static DOCUMENTS: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// Runs until the AI program closes standard input.
pub fn run(documents: std::path::PathBuf) {
    let _ = DOCUMENTS.set(documents);
    log(&format!("ready (version {}, data in {})", INFO.version, engine::store::data_dir().display()));
    serve(std::io::stdin().lock(), std::io::stdout());
}

/// Answers the lines of `input` on `output`; returns when the input ends. Tools run one after the other on
/// their own thread, so the server still answers "ping" during a long search.
pub fn serve(mut input: impl BufRead, output: impl Write + Send + 'static) {
    let output = Arc::new(Mutex::new(output));
    let send = move |answer: Value| {
        let mut out = output.lock().unwrap_or_else(|e| e.into_inner());
        // If the AI program is gone, the input ends as well.
        let _ = writeln!(out, "{answer}").and_then(|_| out.flush());
    };

    let (jobs, inbox) = mpsc::channel::<(Value, &'static Tool<Server>, Value)>();
    let answer = send.clone();
    thread::spawn(move || {
        let mut server = Server::new(Box::new(Lazy::default()), Arc::new(Web::default()));
        for (id, tool, args) in inbox {
            // A defect in one tool must not leave the AI program waiting.
            let res = catch_unwind(AssertUnwindSafe(|| call(id.clone(), tool, &args, &mut server)));
            answer(res.unwrap_or_else(|_| protocol::tool_error(id, &format!("{} stopped with an internal error.", tool.name))));
        }
    });

    let mut line = Vec::new();
    while input.read_until(b'\n', &mut line).is_ok_and(|n| n > 0) {
        let text = String::from_utf8_lossy(&line);
        if !text.trim().is_empty() {
            match handle_message(&text, &INFO, &TOOLS) {
                Reply::Nothing => {}
                Reply::Now(v) => send(v),
                Reply::Call { id, tool, args } => {
                    let _ = jobs.send((id, tool, args));
                }
            }
        }
        line.clear();
    }
}
