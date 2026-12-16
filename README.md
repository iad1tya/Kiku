![Kiku](assets/branding/banner.png)

<h1 align="center">Kiku</h1>

<p align="center">
  <strong>A fast, local-first notes, Markdown, whiteboard, and SQLite database app built in Rust with GPUI.</strong>
</p>

<p align="center">
  <a href="https://github.com/iad1tya/Kiku/releases/latest"><img src="https://img.shields.io/badge/version-v1.0.4-6d28d9" alt="Version v1.0.4"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue" alt="MIT License"></a>
  <a href="https://www.rust-lang.org"><img src="https://img.shields.io/badge/built%20with-Rust%20%2B%20GPUI-orange" alt="Built with Rust and GPUI"></a>
</p>

<p align="center">
  <a href="https://github.com/iad1tya/Kiku/releases/download/v1.0.4/kiku-1.0.4-macos-arm64-unsigned.dmg"><img src="assets/branding/platforms/macos.png" alt="Download for macOS" width="150" height="51"></a>&nbsp;&nbsp;
  <a href="https://github.com/iad1tya/Kiku/releases/download/v1.0.4/kiku-1.0.4-windows-x64-setup.exe"><img src="assets/branding/platforms/windows.svg" alt="Download for Windows" width="150" height="51"></a>&nbsp;&nbsp;
  <a href="https://github.com/iad1tya/Kiku/releases/download/v1.0.4/kiku-1.0.4-x86_64.AppImage"><img src="assets/branding/platforms/linux.svg" alt="Download for Linux" width="150" height="51"></a>
</p>

<p align="center">
  <a href="https://github.com/iad1tya/Kiku/releases/download/v1.0.4/kiku-1.0.4-macos-x86_64-unsigned.dmg">macOS Intel (.dmg)</a> ·
  <a href="https://github.com/iad1tya/Kiku/releases/download/v1.0.4/kiku-1.0.4-linux-x86_64.tar.gz">Linux (.tar.gz)</a> ·
  <a href="https://github.com/iad1tya/Kiku/releases">All Releases</a> ·
  <a href="cloud/README.md">Cloudflare Sync</a> ·
  <a href="skills/kiku/SKILL.md">Agent &amp; CLI</a> ·
  <a href="CHANGELOG.md">Changelog</a>
</p>

## Features

- **Local-First Files**: Your notes stay as plain files on your computer (`~/Documents/Kiku Notes` or any folder you open) with zero lock-in and zero telemetry.
- **Rich Docs & Markdown**: Slash commands, callouts, tables, LaTeX math, Mermaid diagrams, `[[wikilinks]]`, backlinks, inline calculator, and in-place editing for existing Markdown / Obsidian vaults.
- **Interactive Knowledge Graph**: Global and 1-hop/2-hop local force-directed graph with `#tag` filtering, cursor-anchored zoom, pan, fit-to-view, and one-click note navigation.
- **1-Click Kiku Publish (Cloudflare Workers)**: Export any folder (including subfolders, whiteboards, databases, and backlinks) as a responsive, Notion-style static site with natural sorting, `⌘K` search, mobile drawer, and scannable QR code.
- **Whiteboards & SQLite Databases**: Built-in Excalidraw-compatible `.excalidraw` canvas and plain `.sqlite` tables with typed columns, filters, sorting, and note relations.
- **Free Cloudflare Sync**: Self-hosted sync on your own free Cloudflare Worker + Durable Objects / D1 with QR-code device pairing.
- **AI Agent & CLI**: Bundled `kiku-cli`, MCP server, and installable Agent Skill (`npx skills add iad1tya/Kiku`).

## Installation

Install on **macOS** via Homebrew (clears Gatekeeper quarantine and links `kiku-cli` automatically):

```bash
brew install --cask iad1tya/kiku/kiku
```

For **Windows** and **Linux**, use the direct download buttons above or grab the latest installer from [Releases](https://github.com/iad1tya/Kiku/releases/latest).

## Bring-Your-Own Cloudflare Sync

1. Open **Settings › Sync** in Kiku and click **Deploy to Cloudflare** (or see [cloud/README.md](cloud/README.md)).
2. In your Cloudflare Dashboard (**Workers & Pages › `kiku-sync`**):
   - Copy your Worker URL from **Overview** (or **Settings › Domains & Routes**, e.g. `https://kiku-sync.yourname.workers.dev`).
   - Add a `SYNC_TOKEN` secret under **Settings › Variables and Secrets**.
3. Paste your Worker URL and `SYNC_TOKEN` in **Settings › Sync**, then toggle folders on or click **Restore**.

## CLI & AI Agent

Install the Agent Skill or link `kiku-cli` from **Settings › Agent › Install Command**:

```bash
npx skills add iad1tya/Kiku
```

```bash
kiku-cli ls
kiku-cli find "meeting"
kiku-cli read "Kiku Notes/My Note"
```

## Building from Source

Requires the Rust toolchain from [rust-toolchain.toml](rust-toolchain.toml) (plus Xcode Metal Toolchain on macOS, Wayland/X11/Vulkan dev libs on Linux, or MSVC + Windows SDK on Windows).

```bash
# Build & run
cargo build --release -p kiku -p kiku_cli
cargo run --release -p kiku

# Run tests
cargo test -p fdl_core
cargo test -p kiku_cli
```

## License & Acknowledgments

- Licensed under the [MIT License](LICENSE) (see [THIRD_PARTY.md](THIRD_PARTY.md)).
- Built upon **[@s1dashu](https://github.com/s1dashu)**'s **[s1dashu/quiet-md](https://github.com/s1dashu/quiet-md)** — thank you for making this project possible.
