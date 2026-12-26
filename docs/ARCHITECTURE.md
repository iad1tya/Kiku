# Architecture

Kiku is a fast, local-first notes, Markdown, whiteboard, and SQLite database
app built in Rust with GPUI. Notes stay as plain files on the user's computer;
sync and publishing run on the user's own Cloudflare account.

## Repository layout

| Path | What lives there |
| --- | --- |
| `src/` | The desktop app (GPUI UI, editor, boards, graph, settings, publish, AI) |
| `crates/core/` | Core document engine (`fdl_core`) |
| `crates/cli/` | `kiku-cli` — command-line and agent interface |
| `crates/cli-shim/` | CLI launcher shim |
| `crates/web-sync/` | Web sync client (`kiku_web_sync`) |
| `crates/web-parts/` | Shared web components |
| `cloud/` | Cloudflare Worker for bring-your-own sync and publishing |
| `web/` | Web app / published-site runtime |
| `skills/kiku/` | Installable Agent Skill (`npx skills add iad1tya/Kiku`) |
| `assets/` | Branding, icons, fonts, covers, themes, release notes |
| `packaging/` | Platform packaging (macOS, Windows, Linux) |
| `scripts/` | Development and release scripts |
| `tests/` | Integration test fixtures |
| `tools/` | Development harnesses (screenshot/typewriter regression) |
| `vendor/` | Vendored dependencies (e.g. GPUI) |

## Building and testing

See [CONTRIBUTING.md](../CONTRIBUTING.md) for platform setup. In short:

```bash
cargo build --release -p kiku -p kiku_cli
cargo run --release -p kiku

cargo test -p fdl_core
cargo test -p kiku_cli
cargo test -p kiku_web_sync
```

Changes under `cloud/` also need:

```bash
cd cloud
npm install
npm test
npm run typecheck
```

## Conventions

- Read [AGENTS.md](../AGENTS.md) before large changes — it records project
  rules, including protections for the Sync and Publish workflows.
- Keep pull requests focused, include before/after screenshots for UI
  changes, and follow the strict PR template; non-matching PRs and issues
  are closed automatically and reopened once fixed.
- Third-party components and their licences are listed in
  [THIRD_PARTY.md](../THIRD_PARTY.md). Kiku is built upon
  [s1dashu/quiet-md](https://github.com/s1dashu/quiet-md).
