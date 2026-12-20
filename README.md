![Kiku](assets/branding/banner.png)

<h1 align="center">Kiku</h1>

<p align="center">
  <strong>A fast, local-first notes, Markdown, whiteboard, and SQLite database app built in Rust with GPUI.</strong>
</p>

<p align="center">
  <a href="https://github.com/iad1tya/Kiku/releases/latest"><img src="https://img.shields.io/badge/version-v1.0.7-6d28d9" alt="Version v1.0.7"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue" alt="MIT License"></a>
  <a href="https://www.rust-lang.org"><img src="https://img.shields.io/badge/built%20with-Rust%20%2B%20GPUI-orange" alt="Built with Rust and GPUI"></a>
</p>

<p align="center">
  <a href="https://github.com/iad1tya/Kiku/releases/download/v1.0.7/kiku-1.0.7-macos-arm64-unsigned.dmg"><img src="assets/branding/platforms/macos.png" alt="Download for macOS" width="150" height="51"></a>&nbsp;&nbsp;
  <a href="https://github.com/iad1tya/Kiku/releases/download/v1.0.7/kiku-1.0.7-windows-x64-setup.exe"><img src="assets/branding/platforms/windows.svg" alt="Download for Windows" width="150" height="51"></a>&nbsp;&nbsp;
  <a href="https://github.com/iad1tya/Kiku/releases/download/v1.0.7/kiku-1.0.7-x86_64.AppImage"><img src="assets/branding/platforms/linux.svg" alt="Download for Linux" width="150" height="51"></a>
</p>

<p align="center">
  <a href="https://github.com/iad1tya/Kiku/releases/download/v1.0.7/kiku-1.0.7-macos-x86_64-unsigned.dmg">macOS Intel (.dmg)</a> ·
  <a href="https://github.com/iad1tya/Kiku/releases/download/v1.0.7/kiku-1.0.7-linux-x86_64.tar.gz">Linux (.tar.gz)</a> ·
  <a href="https://github.com/iad1tya/Kiku/releases">All Releases</a> ·
  <a href="cloud/README.md">Cloudflare Sync</a> ·
  <a href="skills/kiku/SKILL.md">Agent &amp; CLI</a> ·
  <a href="CHANGELOG.md">Changelog</a>
</p>

## Features

- **Local-First Files**: Your notes stay as plain files on your computer (`~/Documents/Kiku Notes` or any folder you open) with zero lock-in and zero telemetry.
- **Fast GPUI 0.3 Engine**: Hardware-accelerated GPUI 0.3 rendering with ~33 ms typing latency, non-blocking background autosave, and smooth million-character document editing.
- **Rich Docs, Markdown & Inline Code Runner**: Slash commands, callouts, tables, LaTeX math, Mermaid diagrams, `[[wikilinks]]`, backlinks, inline calculator, **Run code blocks directly** (Python, JavaScript, TypeScript, Java, C/C++, Rust, Go, Dart, Ruby, PHP, Swift, Shell) with inline output & timing, multiple cursors (`⌥`-click, `⌘D`, `⇧⌥`-drag), Format Painter (`⌃⌘⇧C` / `⌃⌘⇧V`), embedded pages (`![[page]]`), HTML preview & live HTML blocks, `<page>.assets` per-note image storage, PicGo/PicList image hosting, and Linux PDF export/printing.
- **AI Capabilities (Local & Cloud)**: Unified **API Provider › Sources** card supporting **Local (Ollama)** alongside **OpenAI**, **Anthropic**, **Google Gemini**, **Groq**, **OpenRouter**, and **Custom** endpoints, **Ask Notes** side-panel chat with multi-session history and clickable citations, plus **Voice-to-Notes** dictation via local Whisper.
- **Interactive Knowledge Graph**: Purple-themed global and 1-hop/2-hop local force-directed graph with pre-settled physics, `#tag` filtering, cursor-anchored zoom, pan, fit-to-view, and one-click note navigation.
- **1-Click Kiku Publish (Cloudflare Workers)**: Export any folder (including subfolders, whiteboards, databases, and backlinks) as a responsive, Notion-style static site with **Options** (Worker slug, **Passcode protection** via `worker.js` SHA-256 gate, default theme, `noindex`/`robots.txt`, draft filtering, incremental asset caching), scannable QR code, and **Settings › Published** token health & management.
- **Folder Organization & Safety**: Document & folder locking, `.zip` folder export, per-folder pinning & independent sorting, and non-destructive conflict resolution bars.
- **Whiteboards & SQLite Databases**: Built-in Excalidraw-compatible `.excalidraw` canvas and plain `.sqlite` tables with typed columns, filters, sorting, and note relations.
- **Free Cloudflare Sync**: Self-hosted sync on your own free Cloudflare Worker + Durable Objects / D1 with always-available QR-code device pairing and shared Cloudflare API token setup.
- **AI Agent & CLI**: Bundled `kiku-cli` (including `render` and `window` commands), MCP server, and installable Agent Skill (`npx skills add iad1tya/Kiku`).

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
