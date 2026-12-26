# Kiku — Greptile Review Rules

## Project context
Kiku is a fast, local-first notes, Markdown, whiteboard and SQLite database desktop app (Rust + GPUI, MIT), maintained by Aditya Yadav (iad1tya). Notes stay as plain files on the user's computer. Sync and publishing are bring-your-own Cloudflare. Kiku ships `kiku-cli`, an MCP server and an Agent Skill so people and agents can work together. No telemetry, no lock-in.

Many features already ship even if README/docs don't mention them. Never claim a feature is missing without checking the code.

## Hard rules — flag as high severity
1. **Brand identity untouchable**: no changes to name, logo/icon, colours, visual language, tone, or README presentation without maintainer approval.
2. **Data safety**: flag anything that could lose, corrupt or silently migrate user notes, whiteboards or databases, or write outside user-chosen folders.
3. **Privacy / local-first**: flag telemetry, analytics, tracking, or network calls beyond the user's own configured Cloudflare endpoints.
4. **No secrets**: flag committed API keys, tokens, cookies, credentials, Cloudflare tokens or signing keys.
5. **Licence**: MIT. Flag code copied from incompatible-licence sources; prefer clean-room implementations.

## High-risk areas — maintainer decision required
- Sync / publish (Cloudflare Worker, web-sync)
- Database schema and file formats
- CLI / MCP / Agent Skill access to user data
- Architecture changes, large refactors, new broad-scope dependencies

## Review standards
- Prefer small, scoped diffs. Flag unrelated changes bundled into a PR.
- New logic and bug fixes need tests where the repo has tests for that area.
- CI must be green (Core & CLI Tests (Linux)).
- Rust: flag unjustified `unsafe`, `unwrap`/`expect` on user-data paths, blocking IO on the UI thread, Clippy warnings.
- PRs must follow the strict PR template, with before/after screenshots for UI changes.
