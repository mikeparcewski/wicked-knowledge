# wicked-knowledge

The **3rd engine** of the wicked stack: a knowledge MCP stdio server (`wicked-knowledge-mcp`) over
JSON-RPC 2.0. It owns its **own** SQLite store + FTS + single writer (DEC-1), so curated knowledge
can never co-mingle with code (estate) or experiential memory (memory). Knowledge nodes ride estate
`Other("k*")` kinds; recall **reuses** the `wicked-memory-core` pipeline (`rrf_fuse` / `budget_pack`)
rather than reimplementing it — no second recall path.

Peer engines:
- [`wicked-estate`](https://github.com/mikeparcewski/wicked-estate) — the code graph
- [`wicked-memory`](https://github.com/mikeparcewski/wicked-memory) — experiential memory
- [`wicked-overlay`](https://github.com/mikeparcewski/wicked-overlay) — the cross-store overlay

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
