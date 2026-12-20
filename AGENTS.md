# AGENTS.md — Kiku Engineering & Contribution Guide

This file documents how **Kiku** (`com.kiku.iad1tya`) works across its Rust workspace, UI, document engine, embedded guides, in-app updater, and cross-platform release workflow. AI coding agents and contributors should read this before making changes.

---

## 1. Project Identity & Branding

- **App Name**: `Kiku`
- **Bundle / Package ID**: `com.kiku.iad1tya` (`APP_ID` in `src/main.rs`)
- **Version**: `1.0.0` (Cargo workspace), `100` (bundle/build version code)
- **Repository**: `https://github.com/iad1tya/Kiku`
- **Author**: `iad1tya` (`https://github.com/iad1tya`)
- **Acknowledgments**: Built upon [s1dashu/quiet-md](https://github.com/s1dashu/quiet-md).

> **Rule**: Never reintroduce `Quiet`, `Quiet.md`, `quiet_md`, or `com.s1dashu.quietmd` in user-facing text, packaging, or docs. Note that the hidden per-library metadata directory on disk remains `.quiet` for storage compatibility.

---

## 2. Repository & Crate Architecture

```text
Kiku/
├── src/                        # GPUI application (macOS, Windows, Linux)
│   ├── main.rs                 # Entry point, APP_ID = "com.kiku.iad1tya"
│   ├── app.rs                  # Workspace state, window layout, TextFields, keybindings
│   ├── settings.rs             # Preferences (preferences.json) & Settings UI pages
│   ├── update.rs               # In-app auto-updater (GitHub Releases API)
│   ├── agent_connect.rs        # Settings › Agent (kiku skill + kiku-cli symlink)
│   ├── cloud/                  # Cloud sync runtime & UI (BYO Cloudflare Worker)
│   ├── design/                 # Shared GPUI UI primitives (Card, Button, Field, Item, etc.)
│   ├── editor/                 # Rich text / Markdown editor rendering & input
│   ├── board/                  # Excalidraw-compatible whiteboard
│   ├── table/                  # SQLite database UI
│   └── l10n/                   # Localization tables (default is English)
├── crates/
│   ├── core/ (`fdl_core`)      # GPUI-free document engine, DocxXML, Markdown, SQLite, sync
│   ├── cli/ (`kiku_cli`)       # CLI & MCP binary (`kiku-cli`)
│   └── web-sync/ (`kiku_web_sync`) # Wasm sync worker
├── cloud/                      # Self-hosted Cloudflare Workers (api + web) + D1 + R2
├── shared-mock/                # Built-in Welcome & Guide library embedded by core/build.rs
├── skills/kiku/                # Agent skill (`SKILL.md` + `references/guide.md`)
├── website/                    # Static one-page download site & in-site docs (`website/docs/`)
├── packaging/                  # Platform packaging (Windows .iss, Linux .desktop, AUR, etc.)
├── scripts/                    # Release & packaging scripts (macOS, Windows, Linux)
├── .github/workflows/          # GitHub Actions (`release.yml`)
└── vendor/                     # Vendored GPUI (`vendor/zed`) and platform crates
```

### Key Binary Names
- **GUI App**: `kiku` (root `Cargo.toml`)
- **CLI Tool**: `kiku-cli` (`crates/cli/Cargo.toml` — kept distinct from `kiku` so both binaries coexist inside `Kiku.app/Contents/MacOS/` and `dist/`).

---

## 3. UI & Design System Rules

Kiku uses a custom GPUI design system in `src/design/` and `src/themes.rs`. When editing UI:

1. **Preserve the native look and spacing**:
   - Always use `geo()` tokens (`item_px`, `item_py`, `section_gap`, `field_r`, `text`, `text_xs`) and `color::*` theme tokens (`foreground()`, `muted()`, `muted_foreground()`, `border()`, etc.).
   - Use `Card`, `Item`, `Button`, `Field`, `Separator`, `Notice`, and `group(...)` from `src/design/` and `src/settings.rs` rather than ad-hoc styling.
2. **Settings › General (`src/settings.rs`)**:
   - Interface language defaults to **English** (`Lang::En`) in both `Preferences::default()` and `Preferences::load()`.
   - The Interface language picker is intentionally hidden from Settings › General.
3. **Settings › Agent (`src/agent_connect.rs`)**:
   - Shows the `npx skills add iad1tya/Kiku` install command and the `kiku-cli` section (with **Install Command** on macOS creating a symlink `~/.local/bin/kiku-cli` → `Kiku.app/Contents/MacOS/kiku-cli`).
   - Do not re-add the old `"Let your agent set it up"` prompt card.
4. **Settings › Sync (`src/cloud/ui/page.rs` & `src/cloud/ui/mobile.rs`)**:
   - Uses **Bring-Your-Own Cloudflare Worker**:
     - **Custom Sync Server URL** (`Preferences::sync_server`, wired via `sync_server_field` in `src/app.rs` and `fdl_core::remote::cloud::local::set_api_override`).
     - A guide card with a left-aligned **Deploy to Cloudflare** button (`Act::DeployCloudflare` → `https://deploy.workers.cloudflare.com/?url=https://github.com/iad1tya/Kiku/tree/main/cloud`).
     - Local folders list (`Folders on this computer`).
   - Do **not** re-add Google, Apple, or Email sign-in buttons, or extra account clutter (`sign_ins`, `devices`, `deleted`, `export`).

---

## 4. Built-in Guides & Assets

- **`shared-mock/library/`** (and `shared-mock/library-zh/`) are embedded into `fdl_core` at compile time by `crates/core/build.rs`.
- On first launch, Kiku copies these guides into `~/Documents/Kiku Notes/`.
- **Assets in `shared-mock/library/.assets/guides/`**:
  - `home.png` — Quick Tour screenshot shown in `Welcome to Kiku.xml`.
  - `kiku-cheatsheet.pdf` — Kiku shortcut reference PDF.
  - `meeting-notes.md`, `tables/reading-week.sqlite`, `reading/` — interactive samples.
  - Keep all other guide/board `<img .../>` and `cover="..."` images removed unless explicitly requested.
- **Tests**: Any changes to `shared-mock/library/` or `skills/kiku/references/guide.md` must keep `cargo test -p fdl_core --lib -- guide_import::tests` and `cargo test -p kiku_cli --test cli -- guide_import` passing.

---

## 5. In-App Auto-Updater (`src/update.rs`)

When the user clicks **Settings › About › Check Now** (or during periodic 12h background checks):

1. **Source**: Queries `https://api.github.com/repos/iad1tya/Kiku/releases/latest` using `curl` (respecting system/app proxy settings).
   - If GitHub returns `404` (no releases yet) or `tag_name` is not newer than `CARGO_PKG_VERSION`, it transitions to `State::Current` (*"Kiku is up to date"*).
   - If `QUIET_MD_UPDATE_URL` is set (self-tests), it falls back to `update-<platform>.json` with minisign verification.
2. **Platform Asset Matching (`pick_github_asset`)**:
   - `macos-arm64` → `.zip` matching `arm64`/`aarch64` (or `macos` excluding `x86_64`/`intel`/`dsym`).
   - `macos-x86_64` → `.zip` matching `x86_64`/`x64`/`intel`.
   - `windows-x64` → `.exe` matching `windows`/`setup`/`x64`.
   - `linux-x86_64` → `.AppImage`.
3. **In-App Download & Verification**:
   - Downloads directly into the cache updates directory with live progress (`Downloading… %`).
   - Verifies exact byte size (`bytes.len() == asset.size`).
   - On macOS, unpacks with `ditto -x -k`, runs `codesign --verify --deep --strict` on the unpacked `.app`, and (only if the running bundle has a Developer ID team) checks team match — allowing ad-hoc signed `.app` bundles to update seamlessly.
4. **Install & Restart**:
   - Clicking **Restart to Update** spawns a detached swap helper (`SWAP` on macOS, PowerShell + `/VERYSILENT /UPDATE=1` on Windows, `SWAP_APPIMAGE` on Linux), saves open documents, quits Kiku, swaps the binary/bundle, and relaunches.

---

## 6. Cross-Platform Release Workflow (`.github/workflows/release.yml`)

Pushing any `v*` tag (or triggering `workflow_dispatch`) runs 4 parallel build jobs on GitHub Actions:

| Job | Runner | Script | Outputs |
|---|---|---|---|
| `macos (arm64)` | `macos-15` | `SIGNING_IDENTITY=- MACOS_TARGET=aarch64-apple-darwin scripts/release.sh` | `kiku-<ver>-macos-arm64-unsigned.dmg`, `.zip`, `.sha256` |
| `macos (x86_64)` | `macos-15` | `SIGNING_IDENTITY=- MACOS_TARGET=x86_64-apple-darwin scripts/release.sh` | `kiku-<ver>-macos-x86_64-unsigned.dmg`, `.zip`, `.sha256` |
| `windows` | `windows-latest` | `scripts/package-windows.ps1` (Inno Setup + MSVC) | `kiku-<ver>-windows-x64-setup.exe`, `.sha256` |
| `linux` | `ubuntu-22.04` | `scripts/package-linux.sh` + `scripts/package-appimage.sh` | `kiku-<ver>-x86_64.AppImage`, `.tar.gz`, `.sha256` |

The `publish` job downloads all artifacts and uploads them to the GitHub Release for that tag via `gh release upload` / `gh release create`.

### Cutting a New Release
1. Bump `version` in `Cargo.toml`, `crates/core/Cargo.toml`, `crates/cli/Cargo.toml`, `crates/web-sync/Cargo.toml`, and `packaging/windows/kiku.iss`.
2. Update `CHANGELOG.md`.
3. Commit and push to `main`, then push a matching `vX.Y.Z` tag:
   ```bash
   git add -A
   git commit -m "Release vX.Y.Z"
   git push origin main
   git tag vX.Y.Z
   git push origin vX.Y.Z
   ```

---

## 7. Local Build, Test & macOS Install

```bash
# Run core, CLI, and web-sync tests
cargo test -p fdl_core
cargo test -p kiku_cli
cargo test -p kiku_web_sync

# Build macOS release binaries (requires Xcode MetalToolchain)
MACOSX_DEPLOYMENT_TARGET=13.0 cargo build --release -p kiku -p kiku_cli
```

> **Strict Upstream Porting Rule (Sync, Publish & Branding)**: Whenever porting or syncing features from upstream (`quiet-md`), **NEVER** touch, overwrite, or reintroduce upstream account UI (`Kiku account`, Google/Apple/Email sign-in, E2EE banners) into Kiku's **Sync** (`src/cloud/`) or **Kiku Publish** (`crates/core/src/publish.rs`, `src/publish.rs`) unless explicitly instructed by the user. Preserve Kiku's self-hosted Cloudflare Sync, QR pairing, and Kiku Publish workflows intact.
> **Cleanup**: Always remove `.DS_Store`, `__pycache__`, `*.pyc`, `*.tmp`, `*.bak`, and any staging files before committing.
> **Pre-Push Verification**: Every time before pushing code, always run full local verification (`cargo check -p kiku -p kiku_cli`, `cargo test -p fdl_core`, `cargo test -p kiku_cli`, and `cargo test -p kiku_web_sync`) and fix any failures (including Windows/Linux `build.rs` or `cloud/shared/protocol.json` mismatches) before pushing.
> **Git Commits & Pushes**: Every time code is pushed, always write a clear, proper commit description summarizing what changed and why.
> **Releases**: Whenever the user asks to push a release, always write proper, well-structured release notes (in `CHANGELOG.md` and on the GitHub Release) summarizing all new features, improvements, and fixes.
> **Website & Docs Sync**: Whenever `README.md`, `cloud/README.md`, `skills/kiku/SKILL.md`, or `CHANGELOG.md` are updated, always keep the corresponding pages in `website/docs/` (`getting-started.html`, `cloudflare-sync.html`, `agent-cli.html`, `changelog.html`) in sync (and vice versa).
