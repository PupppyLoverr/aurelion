# Aurelion

Aurelion is a free, open-source desktop agent for macOS, Windows, and Linux.
It combines local voice, semantic computer control, optional vision, background
Ghost Mode, user-selected AI harnesses, local and cloud workspaces, teammates,
swarm execution, and an MCP server.

The native desktop interface is built with Rust and
[`gpui-fast`](https://github.com/longbridge/gpui-fast).

## Implemented foundation

- Safe desktop action plans and cross-platform live input
- Incremental semantic screen graph
- Slash commands, `@` teammates, and `#` context references
- Local Whisper transcription, VAD, and platform speech
- CLI harness execution, OpenUI validation, VM configuration, and swarms
- SQLite FTS5 memory and repeated-workflow detection
- MCP stdio server

## Development

```sh
cargo fmt --all --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo run -p aurelion-desktop
cargo run -p aurelion-cli -- help
```

Start MCP mode with `cargo run -p aurelion-cli -- mcp`.

See [the master plan](docs/MASTER_PLAN.md) for the architecture and roadmap.
