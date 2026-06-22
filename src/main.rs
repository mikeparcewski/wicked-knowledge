//! `wicked-knowledge-mcp` — MCP stdio server: reads newline-delimited JSON-RPC 2.0 from stdin,
//! dispatches to the knowledge engine via [`wicked_knowledge_mcp::handle_request`], writes responses
//! to stdout. The engine opens its OWN store at `$WICKED_KNOWLEDGE_DB` (default `./knowledge.db`) —
//! NOT the code/memory db (DEC-1: knowledge owns its file + FTS + single writer).

use std::io::{BufRead, Write};
use std::time::{SystemTime, UNIX_EPOCH};
use wicked_knowledge_mcp::{KnowledgeEngine, handle_request};

fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn main() {
    let db = std::env::var("WICKED_KNOWLEDGE_DB").unwrap_or_else(|_| "knowledge.db".to_string());
    let mut engine = match KnowledgeEngine::open(&db) {
        Ok(e) => e,
        Err(e) => {
            eprintln!("wicked-knowledge-mcp: failed to open store {db}: {e}");
            std::process::exit(1);
        }
    };

    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();
    for line in stdin.lock().lines() {
        let line = match line {
            Ok(l) if !l.trim().is_empty() => l,
            Ok(_) => continue,
            Err(_) => break,
        };
        let req: serde_json::Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(_) => {
                let _ = writeln!(
                    out,
                    "{}",
                    serde_json::json!({"jsonrpc":"2.0","id":null,"error":{"code":-32700,"message":"Parse error"}})
                );
                let _ = out.flush();
                continue;
            }
        };
        if let Some(resp) = handle_request(&mut engine, now(), &req) {
            if writeln!(out, "{resp}").is_err() {
                break;
            }
            let _ = out.flush();
        }
    }
}
