> **DEPRECATED — 2026-07-06**
> This repository has been superseded by [wicked-estate v0.13.0](https://github.com/mikeparcewski/wicked-estate).
> The `wicked-estate-mcp` binary now includes all knowledge tools (`knowledge.ingest`, `knowledge.write`,
> `knowledge.relate`, `knowledge.recall`, `knowledge.coverage`, `knowledge.relate_code`,
> `knowledge.recall_about_code`) in the unified server.
> **Migration:** replace `"command": "wicked-knowledge-mcp"` with `"command": "wicked-estate-mcp"` in your MCP config.
> This repository is archived and will not receive further updates.

```
          _      _            _       _                        _          _            
__      _(_) ___| | _____  __| |     | | ___ __   _____      _| | ___  __| | __ _  ___ 
\ \ /\ / / |/ __| |/ / _ \/ _` |_____| |/ / '_ \ / _ \ \ /\ / / |/ _ \/ _` |/ _` |/ _ \
 \ V  V /| | (__|   <  __/ (_| |_____|   <| | | | (_) \ V  V /| |  __/ (_| | (_| |  __/
  \_/\_/ |_|\___|_|\_\___|\__,_|     |_|\_\_| |_|\___/ \_/\_/ |_|\___|\__,_|\__, |\___|
                                                                            |___/ 
```

The **3rd engine** of the wicked stack: a knowledge MCP stdio server (`wicked-knowledge-mcp`) over
JSON-RPC 2.0. It owns its **own** SQLite store + FTS + single writer (DEC-1), so curated knowledge
can never co-mingle with code (estate) or experiential memory (memory). Knowledge nodes ride estate
`Other("k*")` kinds; recall **reuses** the `wicked-memory-core` pipeline (`rrf_fuse` / `budget_pack`)
rather than reimplementing it — no second recall path.

## The wicked stack

Four local-first engines for AI agents, composed into one graph — each owns its store (they never co-mingle):

| Engine | Role |
|---|---|
| [`wicked-estate`](https://github.com/mikeparcewski/wicked-estate) | the code graph — symbols, calls, blast-radius, scoped context |
| [`wicked-memory`](https://github.com/mikeparcewski/wicked-memory) | 5-tier experiential memory — capture / recall / reflect |
| **`wicked-knowledge`** (this repo) | curated, citable knowledge with typed relations |
| [`wicked-overlay`](https://github.com/mikeparcewski/wicked-overlay) | the cross-store bridge — recall a doc from a code seed (zero lexical overlap) |

## Build

```sh
cargo build                      # default (lexical recall)
cargo build --features semantic  # + model2vec semantic recall via estate-retrieve
```

Cross-repo deps (`wicked-estate-*`, `wicked-memory-core`) resolve from sibling checkouts during
local development (path) and from crates.io once published (version). **Publish order:
estate → memory → knowledge.**

## Install

```sh
cargo install wicked-knowledge-mcp
```

## Release

Publishing is tag-triggered (`.github/workflows/publish.yml`): push a `vX.Y.Z` tag once
`wicked-estate-*` and `wicked-memory-core` are on crates.io at the pinned version. Locally:
`./scripts/publish.sh` (or `--dry-run`).
