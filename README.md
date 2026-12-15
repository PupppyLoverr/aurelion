# Aurelion

Aurelion is a free, open-source desktop agent for macOS, Windows, and Linux.
It combines local voice, semantic computer control, optional vision, background
Ghost Mode, user-selected AI harnesses, local and cloud workspaces, teammates,
swarm execution, and an MCP server.

The native desktop interface is built with Rust and
[`gpui-fast`](https://github.com/longbridge/gpui-fast).

## Development

```sh
cargo test --workspace
cargo run -p aurelion-desktop
cargo run -p aurelion-cli -- help
```

See [the master plan](docs/MASTER_PLAN.md) for the architecture and roadmap.
