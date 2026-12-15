#!/usr/bin/env bash
set -euo pipefail

echo "=== 1. Command Parser Demo ==="
cargo run -q -p aurelion-cli -- parse '/swarm @atlas @nova #github #window triage open issues'

echo "=== 2. Semantic Screen Observation Demo (Vision-Free) ==="
cargo run -q -p aurelion-cli -- observe 15 || true

echo "=== 3. Persistent Local Memory Demo ==="
cargo run -q -p aurelion-cli -- memory add preference "Use Ghost Mode when user is typing"
cargo run -q -p aurelion-cli -- memory search Ghost

echo "=== 4. MCP Server Demo ==="
printf '{"jsonrpc":"2.0","id":1,"method":"tools/list"}\n{"jsonrpc":"2.0","id":2,"method":"tools/call","params":{"name":"parse_command","arguments":{"input":"/ghost @ops #cloud resume instabox"}}}\n' | cargo run -q -p aurelion-cli -- mcp

echo "=== 5. Local Speech Synthesis Demo ==="
cargo run -q -p aurelion-cli -- speak "Aurelion demo complete" || true
