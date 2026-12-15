# Contributor Notes

- Keep the base application lightweight and dependency-conscious.
- Put platform-independent behavior in workspace crates, not the desktop shell.
- Prefer semantic accessibility actions over image-based automation.
- Vision must remain an explicit capability used when semantics are insufficient.
- Run `cargo fmt --all --check`, `cargo clippy --workspace --all-targets -- -D warnings`,
  and `cargo test --workspace` before submitting changes.
