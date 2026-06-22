//! `wicked-knowledge-mcp` — the 3rd engine's MCP stdio server over JSON-RPC 2.0, mirroring
//! `wicked-memory-mcp` (G8). Exposes the knowledge engine's **5 tools** to agents:
//! `knowledge.ingest`, `knowledge.write`, `knowledge.relate`, `knowledge.recall`,
//! `knowledge.coverage`.
//!
//! `lib.rs` holds the **pure dispatcher** [`handle_request`] (unit-tested with canned JSON-RPC, no
//! live client needed); `main.rs` is the stdin→dispatch→stdout loop. `now` is passed in so the
//! dispatcher stays deterministic (the binary supplies the system clock). The store is selected by
//! `$WICKED_KNOWLEDGE_DB` — knowledge keeps its **OWN file + OWN FTS + single writer** (DEC-1), so
//! FTS dilution / multi-writer contention are structurally impossible.

use serde_json::{Value, json};

pub mod engine;
pub use engine::{KClass, KNode, KnowledgeEngine};

pub const SERVER_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Shown to the agent at `initialize` — what this engine is and how to drive it.
pub const SERVER_INSTRUCTIONS: &str = "\
wicked-knowledge: a curated, citable knowledge base with TYPED relations — the 3rd engine alongside \
code (wicked-estate) and memory (wicked-memory). Ingest documents with `knowledge.ingest`, add a \
single node with `knowledge.write`, type a relation between two nodes with `knowledge.relate` (always \
a typed Other(\"<rel>\") edge, never an opaque see-also slug), retrieve a grounded slice with \
`knowledge.recall`, and check coverage/gaps with `knowledge.coverage`. The relation-typing pass \
(the ontology-expedition skill) is the bar OVER a flat brain. See resources/list for the bundled \
skills (skill://…/SKILL.md).";

/// The 5 knowledge skills bundled WITH this server, surfaced as MCP resources (`skill://` scheme).
/// Embedded at compile time so they travel with the binary (D-S.1–D-S.5). Full bodies are refined by
/// T-B-PRE-SKILLS / T-B-SKILLS; the scaffold ships the method + pointer so the surface is real.
const SKILLS: &[(&str, &str, &str)] = &[
    (
        "knowledge-ingest",
        "Ingest a document into the knowledge base as doc + chunks (supports knowledge.ingest).",
        include_str!("../skills/knowledge-ingest/SKILL.md"),
    ),
    (
        "ontology-expedition",
        "The relation-typing pass — write TYPED Other(\"<rel>\") edges between concepts (the bar over a flat brain; supports knowledge.relate).",
        include_str!("../skills/ontology-expedition/SKILL.md"),
    ),
    (
        "knowledge-curation",
        "Resolve duplicates collapse-but-surface and keep the base clean (supports knowledge.write/relate).",
        include_str!("../skills/knowledge-curation/SKILL.md"),
    ),
    (
        "cited-answer",
        "Answer a question with a grounded, cited slice (supports knowledge.recall).",
        include_str!("../skills/cited-answer/SKILL.md"),
    ),
    (
        "gap-hunting",
        "Turn recall misses into ingest tasks (supports knowledge.coverage).",
        include_str!("../skills/gap-hunting/SKILL.md"),
    ),
];

fn ok(id: &Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}
fn err(id: &Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}
/// Wrap a plain string in the MCP `tools/call` content envelope.
fn content(text: String) -> Value {
    json!({ "content": [ { "type": "text", "text": text } ] })
}
/// A TOOL-execution failure (MCP `isError:true`), distinct from a JSON-RPC protocol error.
fn tool_error(text: String) -> Value {
    json!({ "content": [ { "type": "text", "text": text } ], "isError": true })
}

fn class_of(s: &str) -> KClass {
    match s {
        "kdoc" | "doc" => KClass::Doc,
        "ksection" | "section" => KClass::Section,
        "kconcept" | "concept" => KClass::Concept,
        _ => KClass::Chunk,
    }
}

/// The 5 knowledge tools with JSON-Schema input definitions (`tools/list`).
pub fn tool_defs() -> Value {
    json!([
        {
            "name": "knowledge.ingest",
            "description": "Ingest a document: write a doc node + one chunk node per chunk (each derived_from the doc).",
            "inputSchema": { "type": "object", "required": ["title", "chunks"], "properties": {
                "title": {"type": "string"},
                "chunks": {"type": "array", "items": {"type": "string"}},
                "scope": {"type": "string"},
                "source": {"type": "string", "description": "provenance, e.g. a file path or URL"}
            }}
        },
        {
            "name": "knowledge.write",
            "description": "Write ONE knowledge node (doc/section/chunk/concept). Returns its stable id.",
            "inputSchema": { "type": "object", "required": ["content"], "properties": {
                "content": {"type": "string"},
                "class": {"type": "string", "enum": ["doc","section","chunk","concept"]},
                "scope": {"type": "string"},
                "source": {"type": "string"}
            }}
        },
        {
            "name": "knowledge.relate",
            "description": "Add ONE TYPED relation (Other(\"<rel>\") edge) between two existing node ids, with confidence + provenance. Both endpoints must have a live node (else isError).",
            "inputSchema": { "type": "object", "required": ["src", "tgt", "rel"], "properties": {
                "src": {"type": "string"},
                "tgt": {"type": "string"},
                "rel": {"type": "string", "description": "the relation type, e.g. governs, refines, contradicts"},
                "confidence": {"type": "number"},
                "provenance": {"type": "string"}
            }}
        },
        {
            "name": "knowledge.recall",
            "description": "Standalone recall: the most relevant token-budgeted knowledge slice for a query (keyword ∪ vector, RRF-fused).",
            "inputSchema": { "type": "object", "required": ["query"], "properties": {
                "query": {"type": "string"},
                "token_budget": {"type": "integer"}
            }}
        },
        {
            "name": "knowledge.coverage",
            "description": "Coverage: node counts (optionally per class) and the count of logged recall misses (gap-hunting input).",
            "inputSchema": { "type": "object", "properties": {
                "class": {"type": "string", "enum": ["doc","section","chunk","concept"]}
            }}
        }
    ])
}

/// Pure JSON-RPC dispatcher. Returns `None` for notifications (no `id`, or a `notifications/*`
/// method) per JSON-RPC 2.0 §4.1.
pub fn handle_request(engine: &mut KnowledgeEngine, now: i64, req: &Value) -> Option<Value> {
    let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("");
    let id = match req.get("id").cloned() {
        Some(id) if !method.starts_with("notifications/") => id,
        _ => return None,
    };
    match method {
        "initialize" => Some(ok(
            &id,
            json!({
                "protocolVersion": "2024-11-05",
                "capabilities": { "tools": {}, "resources": {} },
                "serverInfo": { "name": "wicked-knowledge", "version": SERVER_VERSION },
                "instructions": SERVER_INSTRUCTIONS
            }),
        )),
        "tools/list" => Some(ok(&id, json!({ "tools": tool_defs() }))),
        "tools/call" => Some(handle_call(engine, now, &id, req)),
        "resources/list" => Some(ok(
            &id,
            json!({ "resources": SKILLS.iter().map(|(n, d, _)| json!({
                "uri": format!("skill://{n}/SKILL.md"),
                "name": format!("{n}/SKILL.md"),
                "description": d,
                "mimeType": "text/markdown"
            })).collect::<Vec<_>>() }),
        )),
        "resources/read" => {
            let uri = req
                .get("params")
                .and_then(|p| p.get("uri"))
                .and_then(|u| u.as_str())
                .unwrap_or("");
            match SKILLS
                .iter()
                .find(|(n, _, _)| uri == format!("skill://{n}/SKILL.md"))
            {
                Some((_, _, body)) => Some(ok(
                    &id,
                    json!({ "contents": [ { "uri": uri, "mimeType": "text/markdown", "text": body } ] }),
                )),
                None => Some(err(&id, -32602, &format!("unknown resource: {uri}"))),
            }
        }
        _ => Some(err(&id, -32601, "Method not found")),
    }
}

fn handle_call(engine: &mut KnowledgeEngine, now: i64, id: &Value, req: &Value) -> Value {
    let params = req.get("params").cloned().unwrap_or(Value::Null);
    let name = params.get("name").and_then(|n| n.as_str()).unwrap_or("");
    let a = params.get("arguments").cloned().unwrap_or(json!({}));
    let s = |k: &str| a.get(k).and_then(|v| v.as_str()).map(str::to_string);
    let arr = |k: &str| {
        a.get(k)
            .and_then(|v| v.as_array())
            .map(|xs| {
                xs.iter()
                    .filter_map(|x| x.as_str().map(str::to_string))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default()
    };

    let result: Result<Value, String> = match name {
        "knowledge.ingest" => {
            let Some(title) = s("title") else {
                return err(id, -32602, "title required");
            };
            let chunks = arr("chunks");
            if chunks.is_empty() {
                return err(id, -32602, "chunks required (non-empty)");
            }
            engine
                .ingest(
                    &title,
                    &chunks,
                    &s("scope").unwrap_or_default(),
                    &s("source").unwrap_or_default(),
                    now,
                )
                .map(|(doc, ch)| content(format!("ingested doc {} + {} chunk(s)", doc.0, ch.len())))
                .map_err(|e| e.to_string())
        }
        "knowledge.write" => {
            let Some(c) = s("content") else {
                return err(id, -32602, "content required");
            };
            let kn = KNode::new(
                class_of(&s("class").unwrap_or_else(|| "chunk".into())),
                c,
                s("scope").unwrap_or_default(),
                s("source").unwrap_or_default(),
                now,
            );
            engine
                .write(&kn)
                .map(|sym| content(format!("wrote {}", sym.0)))
                .map_err(|e| e.to_string())
        }
        "knowledge.relate" => {
            let (Some(src), Some(tgt), Some(rel)) = (s("src"), s("tgt"), s("rel")) else {
                return err(id, -32602, "src, tgt, rel all required");
            };
            let conf = a.get("confidence").and_then(|v| v.as_f64()).unwrap_or(0.8);
            let prov = s("provenance").unwrap_or_else(|| "knowledge.relate".into());
            match engine.relate(
                &wicked_estate_core::SymbolId(src),
                &wicked_estate_core::SymbolId(tgt),
                &rel,
                conf,
                &prov,
            ) {
                Ok(()) => Ok(content(format!("related (typed: {rel})"))),
                // A dangling endpoint is a TOOL error (isError:true), NOT a silent Ok (R1).
                Err(e) => return ok(id, tool_error(format!("relate failed: {e}"))),
            }
        }
        "knowledge.recall" => {
            let Some(q) = s("query") else {
                return err(id, -32602, "query required");
            };
            let budget = a
                .get("token_budget")
                .and_then(|v| v.as_u64())
                .unwrap_or(2000) as usize;
            engine
                .recall(&q, budget, now)
                .map(|hits| {
                    if hits.is_empty() {
                        content("(no relevant knowledge)".into())
                    } else {
                        let lines: Vec<String> = hits
                            .iter()
                            .map(|h| {
                                if h.source.is_empty() {
                                    h.content.clone()
                                } else {
                                    format!("{} [{}]", h.content, h.source)
                                }
                            })
                            .collect();
                        content(lines.join("\n"))
                    }
                })
                .map_err(|e| e.to_string())
        }
        "knowledge.coverage" => {
            let class = s("class").map(|c| class_of(&c));
            engine
                .count(class)
                .map(|n| {
                    content(format!(
                        "{n} knowledge node(s); {} recall miss(es) logged",
                        engine.misses().len()
                    ))
                })
                .map_err(|e| e.to_string())
        }
        other => return err(id, -32601, &format!("unknown tool: {other}")),
    };

    match result {
        Ok(v) => ok(id, v),
        Err(e) => ok(id, tool_error(format!("tool error: {e}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn engine() -> KnowledgeEngine {
        KnowledgeEngine::in_memory().unwrap()
    }

    #[test]
    fn initialize_and_tools_list_has_five_tools() {
        let mut e = engine();
        let init = handle_request(
            &mut e,
            1,
            &json!({"jsonrpc":"2.0","id":1,"method":"initialize"}),
        )
        .unwrap();
        assert_eq!(init["result"]["serverInfo"]["name"], "wicked-knowledge");
        let list = handle_request(
            &mut e,
            1,
            &json!({"jsonrpc":"2.0","id":2,"method":"tools/list"}),
        )
        .unwrap();
        let tools = list["result"]["tools"].as_array().unwrap();
        assert_eq!(tools.len(), 5);
        for t in [
            "knowledge.ingest",
            "knowledge.write",
            "knowledge.relate",
            "knowledge.recall",
            "knowledge.coverage",
        ] {
            assert!(tools.iter().any(|x| x["name"] == t), "missing tool {t}");
        }
    }

    #[test]
    fn ingest_then_recall_round_trips_over_jsonrpc() {
        // T-B-KMCP behavioral gate (M2's new-crate rule): canned JSON-RPC in → ids out → recall
        // returns the chunk. NOT a test that re-states the tool count.
        let mut e = engine();
        let ing = handle_request(
            &mut e,
            1,
            &json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{
                "name":"knowledge.ingest","arguments":{
                    "title":"Auth design",
                    "chunks":["Sessions are signed with a rotating JWT key.","Logout revokes the refresh token."],
                    "scope":"project:auth","source":"docs/auth.md"
                }}}),
        )
        .unwrap();
        assert!(
            ing["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("ingested doc"),
            "ingest should report success"
        );
        let rec = handle_request(
            &mut e,
            2,
            &json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{
                "name":"knowledge.recall","arguments":{"query":"how are sessions signed"}}}),
        )
        .unwrap();
        assert!(
            rec["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .to_lowercase()
                .contains("jwt"),
            "recall must surface the ingested JWT chunk"
        );
    }

    #[test]
    fn write_node_persists_and_is_recallable_over_jsonrpc() {
        // T-B-KMCP (write half): write ONE node through the real JSON-RPC dispatch, then prove it
        // (a) PERSISTED — coverage's node count goes 0 → 1 — and (b) is RECALLABLE — recall surfaces
        // its distinctive content. NOT a test that re-states the tool exists.
        let mut e = engine();
        // before: an empty knowledge base reports zero nodes.
        let cov0 = handle_request(
            &mut e,
            1,
            &json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{
                "name":"knowledge.coverage","arguments":{}}}),
        )
        .unwrap();
        assert!(
            cov0["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .starts_with("0 knowledge node(s)"),
            "fresh engine must report 0 nodes"
        );
        // write a single concept node with a distinctive token.
        let w = handle_request(
            &mut e,
            2,
            &json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{
                "name":"knowledge.write","arguments":{
                    "content":"The reconciliation ledger is rebuilt nightly from the append-only journal.",
                    "class":"concept","scope":"project:ledger","source":"docs/ledger.md"}}}),
        )
        .unwrap();
        let wrote = w["result"]["content"][0]["text"].as_str().unwrap();
        assert!(
            wrote.starts_with("wrote "),
            "write should report the new id, got: {wrote}"
        );
        assert!(
            w["result"].get("isError").is_none(),
            "a valid write must NOT be a tool error"
        );
        // (a) persisted: coverage now reports exactly one node.
        let cov1 = handle_request(
            &mut e,
            3,
            &json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{
                "name":"knowledge.coverage","arguments":{}}}),
        )
        .unwrap();
        assert!(
            cov1["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .starts_with("1 knowledge node(s)"),
            "after one write, coverage must report 1 node, got: {}",
            cov1["result"]["content"][0]["text"]
        );
        // (b) recallable: recall surfaces the just-written content by its distinctive token.
        let rec = handle_request(
            &mut e,
            4,
            &json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{
                "name":"knowledge.recall","arguments":{"query":"how is the reconciliation ledger rebuilt"}}}),
        )
        .unwrap();
        assert!(
            rec["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("reconciliation ledger"),
            "recall must surface the written node, got: {}",
            rec["result"]["content"][0]["text"]
        );
    }

    #[test]
    fn coverage_reports_node_count_and_recall_misses_over_jsonrpc() {
        // T-B-COVERAGE: coverage is the gap-hunting metric — it must report the RIGHT counts.
        // Assert all three facets it exposes: a recall MISS against the empty base is tallied, the
        // total node count after a known fixture (1 doc + 2 chunks) is exact, and the per-class
        // count is exact. (The miss is driven against the empty base because that is the one
        // recall outcome that is empty DETERMINISTICALLY — the vector ANN always returns its k
        // nearest once any embedding exists, so an "off-topic" query on a populated base is not a
        // reliable miss; an empty base has nothing to return.)
        let mut e = engine();
        // 1) baseline: empty base, no misses.
        let cov0 = handle_request(
            &mut e,
            1,
            &json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{
                "name":"knowledge.coverage","arguments":{}}}),
        )
        .unwrap();
        assert_eq!(
            cov0["result"]["content"][0]["text"].as_str().unwrap(),
            "0 knowledge node(s); 0 recall miss(es) logged",
            "fresh base: zero nodes, zero misses"
        );
        // 2) a recall against the empty base is an honest miss → tallied by coverage.
        let miss = handle_request(
            &mut e,
            2,
            &json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{
                "name":"knowledge.recall","arguments":{"query":"how does the cache evict entries"}}}),
        )
        .unwrap();
        assert!(
            miss["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("no relevant knowledge"),
            "recall on an empty base must be the honest-empty marker"
        );
        let cov_miss = handle_request(
            &mut e,
            3,
            &json!({"jsonrpc":"2.0","id":3,"method":"tools/call","params":{
                "name":"knowledge.coverage","arguments":{}}}),
        )
        .unwrap();
        assert_eq!(
            cov_miss["result"]["content"][0]["text"].as_str().unwrap(),
            "0 knowledge node(s); 1 recall miss(es) logged",
            "coverage must surface the one logged recall miss (the gap-hunting input)"
        );
        // 3) ingest a known fixture: 1 doc + 2 chunks = 3 nodes; the miss tally is unchanged.
        handle_request(
            &mut e,
            4,
            &json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{
                "name":"knowledge.ingest","arguments":{
                    "title":"Caching design",
                    "chunks":["The cache uses an LRU eviction policy.","Stale entries expire after sixty seconds."],
                    "scope":"project:cache","source":"docs/cache.md"
                }}}),
        )
        .unwrap();
        let cov = handle_request(
            &mut e,
            5,
            &json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{
                "name":"knowledge.coverage","arguments":{}}}),
        )
        .unwrap();
        assert_eq!(
            cov["result"]["content"][0]["text"].as_str().unwrap(),
            "3 knowledge node(s); 1 recall miss(es) logged",
            "coverage must count 1 doc + 2 chunks, miss tally still 1"
        );
        // 4) per-class: exactly one doc node (the fixture's single doc).
        let cov_doc = handle_request(
            &mut e,
            6,
            &json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{
                "name":"knowledge.coverage","arguments":{"class":"doc"}}}),
        )
        .unwrap();
        assert!(
            cov_doc["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .starts_with("1 knowledge node(s)"),
            "per-class coverage must report exactly 1 doc node, got: {}",
            cov_doc["result"]["content"][0]["text"]
        );
    }

    #[test]
    fn relate_dangling_target_is_tool_error_not_silent_ok() {
        // T-B-RELATE (B-2/B6, the same-store half): relate to a node-less target returns isError:true,
        // never a silent Ok that persists a dangling-but-traversable edge.
        let mut e = engine();
        // write one real node to be the source.
        let w = handle_request(
            &mut e,
            1,
            &json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{
                "name":"knowledge.write","arguments":{"content":"a real concept","class":"concept"}}}),
        )
        .unwrap();
        let src_line = w["result"]["content"][0]["text"].as_str().unwrap();
        let src_id = src_line.trim_start_matches("wrote ").to_string();
        let rel = handle_request(
            &mut e,
            2,
            &json!({"jsonrpc":"2.0","id":2,"method":"tools/call","params":{
                "name":"knowledge.relate","arguments":{
                    "src":src_id,"tgt":"synthetic-does-not-exist","rel":"governs"}}}),
        )
        .unwrap();
        assert_eq!(
            rel["result"]["isError"], true,
            "a dangling target must be isError:true"
        );
    }

    #[test]
    fn five_skills_bundled_as_resources() {
        let mut e = engine();
        let list = handle_request(
            &mut e,
            1,
            &json!({"jsonrpc":"2.0","id":1,"method":"resources/list"}),
        )
        .unwrap();
        let rs = list["result"]["resources"].as_array().unwrap();
        assert_eq!(rs.len(), 5);
        for n in [
            "knowledge-ingest",
            "ontology-expedition",
            "knowledge-curation",
            "cited-answer",
            "gap-hunting",
        ] {
            let uri = format!("skill://{n}/SKILL.md");
            assert!(rs.iter().any(|r| r["uri"] == uri), "missing skill {n}");
            let read = handle_request(
                &mut e,
                1,
                &json!({"jsonrpc":"2.0","id":2,"method":"resources/read","params":{"uri":uri}}),
            )
            .unwrap();
            assert!(
                !read["result"]["contents"][0]["text"]
                    .as_str()
                    .unwrap()
                    .is_empty()
            );
        }
    }

    #[test]
    fn notifications_have_no_response_and_unknowns_error() {
        let mut e = engine();
        assert!(
            handle_request(
                &mut e,
                1,
                &json!({"jsonrpc":"2.0","method":"notifications/initialized"})
            )
            .is_none()
        );
        let m =
            handle_request(&mut e, 1, &json!({"jsonrpc":"2.0","id":9,"method":"bogus"})).unwrap();
        assert_eq!(m["error"]["code"], -32601);
        let t = handle_request(&mut e, 1, &json!({"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"knowledge.nope","arguments":{}}})).unwrap();
        assert_eq!(t["error"]["code"], -32601);
        let r = handle_request(&mut e, 1, &json!({"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"knowledge.recall","arguments":{}}})).unwrap();
        assert_eq!(r["error"]["code"], -32602);
    }
}
