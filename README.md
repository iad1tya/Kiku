![Kiku](docs/images/banner.png)

<h1 align="center">Kiku</h1>

<p align="center">
  <strong>A fast, local-first rich text notes, Markdown, whiteboard, and database app built in Rust with GPUI.</strong>
</p>

<p align="center">
  <a href="https://github.com/iad1tya/Kiku/releases"><img src="https://img.shields.io/badge/version-v1.0.0-6d28d9" alt="Version v1.0.0"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue" alt="MIT License"></a>
  <a href="https://www.rust-lang.org"><img src="https://img.shields.io/badge/built%20with-Rust%20%2B%20GPUI-orange" alt="Built with Rust and GPUI"></a>
</p>

---

## Overview

**Kiku** (`com.kiku.iad1tya`) is a local-first workspace for notes, Markdown files, Excalidraw-compatible whiteboards, and SQLite-backed databases. No mandatory account, no cloud lock-in — your library lives as plain files in `~/Documents/Kiku Notes` (or any folder you open on disk).

Built by **[iad1tya](https://github.com/iad1tya)**.

---

## Features

- **Rich Documents & Markdown**: Write with slash commands (`/`), live Markdown shortcuts (`#`, `-`, `**bold**`, ` ``` `), callouts, multi-column layouts, tables, LaTeX math, and Mermaid diagrams.
- **In-Place Markdown & Obsidian Vaults**: Open and edit `.md` files or entire Obsidian vaults directly where they live without rewriting untouched lines or front matter.
- **Boards (Whiteboards)**: Built-in Excalidraw-compatible `.excalidraw` canvas for diagrams, connected arrows, sticky notes, and sketches.
- **Databases (SQLite)**: Plain `.sqlite` tables with typed fields (dates, selects, ratings, formulas, relations to notes), filters, sorting, and grouping.
- **Focus & Power Tools**: Tabs, split panes, outline navigation, backlinks, full-text search (`⌘ J`), focus mode (`⌘ .`), typewriter mode, Vim keybindings, and global quick notes (`⌥ Space`).
- **AI Agent & CLI Ready**: Ships with `kiku-cli` and an installable Agent Skill (`skills/kiku/`) so AI coding assistants (Claude Code, Codex, etc.) can read, search, and edit your notes safely.
- **Bring-Your-Own Cloudflare Sync**: Optional end-to-end Worker sync (`cloud/`) that you can deploy to your own free Cloudflare account (Workers + D1 + R2) and connect via **Settings › Sync › Custom Sync Server URL**.

---

## Project Structure

```text
Kiku/
├── src/                  # Desktop GPUI application UI
├── crates/
│   ├── core/             # Document engine (fdl_core): DocxXML, Markdown, SQLite, sync
│   ├── cli/              # Command-line & MCP interface (kiku-cli)
│   └── web-sync/         # WebAssembly sync worker (kiku_web_sync)
├── cloud/                # Optional self-hosted Cloudflare Workers + D1 + R2 sync backend
├── packaging/            # Platform packaging (macOS, Windows, Linux, AUR)
├── scripts/              # Build, release, packaging, and verification scripts
├── skills/kiku/          # AI agent skill definition and reference guide
├── shared-mock/          # Built-in welcome & guide library
├── docs/                 # Architecture, design specs, format docs, and release notes
└── vendor/               # Vendored GPUI and platform crates
```

---

## Building from Source

### Prerequisites

- **Rust**: Toolchain specified in [rust-toolchain.toml](rust-toolchain.toml)
- **macOS**: Xcode + Metal Toolchain (`xcodebuild -downloadComponent MetalToolchain`)
- **Linux**: Wayland/X11, Fontconfig, and Vulkan development libraries (see [scripts/linux-deps.sh](scripts/linux-deps.sh))
- **Windows**: MSVC toolchain + Windows SDK (`rc.exe`)

### Build & Run (macOS / Linux / Windows)

```bash
# Build release app and CLI
cargo build --release -p kiku -p kiku_cli

# Run the app
cargo run --release -p kiku
```

### Run Tests

```bash
# Core document engine tests
cargo test -p fdl_core

# CLI and integration tests
cargo test -p kiku_cli

# Web sync tests
cargo test -p kiku_web_sync
```

### Platform Packaging

- **macOS `.app` / `.dmg`**: See [scripts/release.sh](scripts/release.sh) and [scripts/make-dmg.sh](scripts/make-dmg.sh).
- **Windows Installer**: See [packaging/windows/kiku.iss](packaging/windows/kiku.iss) and [scripts/package-windows.ps1](scripts/package-windows.ps1).
- **Linux AppImage / Tarball**: See [scripts/package-appimage.sh](scripts/package-appimage.sh) and [scripts/package-linux.sh](scripts/package-linux.sh).

---

## Bring-Your-Own Cloudflare Sync

Kiku supports syncing folders across devices using your own free Cloudflare account:

1. Deploy the Worker in [cloud/](cloud/) to your Cloudflare account (using the **Deploy to Cloudflare** button in **Settings › Sync** or `npx wrangler deploy` inside `cloud/`).
2. Copy your deployed `*.workers.dev` URL.
3. Paste it into **Settings › Sync › Custom Sync Server URL** and toggle sync on for any folder.

See [cloud/README.md](cloud/README.md) and [docs/design/cloud-sync.md](docs/design/cloud-sync.md) for deployment details.

---

## CLI & AI Agent Integration

Kiku bundles `kiku-cli` inside the app. On macOS, open **Settings › Agent** and click **Install Command** to link `kiku-cli` into `~/.local/bin/kiku-cli`.

```bash
kiku-cli ls
kiku-cli find "meeting"
kiku-cli read "Kiku Notes/Welcome to Kiku"
```

See [docs/AGENT_INSTALL.md](docs/AGENT_INSTALL.md) and [skills/kiku/SKILL.md](skills/kiku/SKILL.md) for details.

---

## Documentation

- [Architecture Overview](docs/ARCHITECTURE.md)
- [Document Format (DocxXML)](docs/FORMAT.md)
- [Themes & Styling](docs/THEMES.md)
- [Fonts](docs/FONTS.md)
- [Performance Notes](docs/PERFORMANCE.md)
- [AI Agent Setup](docs/AGENT_INSTALL.md)
- [Contributing Guide](CONTRIBUTING.md)
- [Security Policy](SECURITY.md)
- [Code of Conduct](CODE_OF_CONDUCT.md)
- [Changelog](CHANGELOG.md)

---

## License

Licensed under the [MIT License](LICENSE). See [THIRD_PARTY.md](THIRD_PARTY.md) for third-party notices.

---

## Acknowledgments

Special thanks to **[@s1dashu](https://github.com/s1dashu)** and the original **[s1dashu/quiet-md](https://github.com/s1dashu/quiet-md)** repository — this project was built on top of their incredible work and would not have been possible without it.
