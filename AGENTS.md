# Agent Guide

## Project Shape

- `saker`: Rust HTTP backend for provider search.
- `saker` (including `saker/src/saker_core.rs`) holds core search logic and domain models.
- `falco`: Next.js frontend webapp.

Keep provider-specific integrations out of HTTP handlers. Add or replace them behind
`ProviderAggregator` in `saker/src/saker_core.rs` first, then expose stable API changes through
`saker`.

## Checks Before Handoff

Run these from the repo root:

```sh
cd saker
cargo fmt --all --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
cd falco
bun install --frozen-lockfile
bun run lint
bun run build
```

For cloud agents, follow `docs/agent-environment.md`.
