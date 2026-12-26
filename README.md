![Kiku](assets/branding/banner.png)

<h1 align="center">Kiku</h1>

<p align="center">
  <strong>Your notes, on your computer.</strong><br>
  A fast, local-first notes, Markdown, whiteboard, and SQLite database app built in Rust with GPUI.
</p>

<p align="center">
  <a href="https://github.com/iad1tya/Kiku/releases/latest"><img src="https://img.shields.io/github/v/release/iad1tya/Kiku?color=6d28d9&label=version" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue" alt="MIT License"></a>
  <a href="https://github.com/iad1tya/Kiku/actions/workflows/ci.yml"><img src="https://github.com/iad1tya/Kiku/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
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
  <a href="https://github.com/iad1tya/Kiku/releases">All releases</a> ·
  <a href="CHANGELOG.md">Changelog</a> ·
  <a href="https://x.com/useKikuApp">X</a>
</p>

Most notes apps ask you to move your work into their world. Kiku works the
other way round: your notes stay as plain files on your computer, in a folder
you choose, with zero lock-in and zero telemetry. Sync and publishing run on
your own Cloudflare account — free, and yours.

## Contents

- [Features](#features)
- [Installation](#installation)
- [Bring-your-own Cloudflare sync](#bring-your-own-cloudflare-sync)
- [CLI & AI agent](#cli--ai-agent)
- [Building from source](#building-from-source)
- [Community & support](#community--support)
- [Contributing](#contributing)
- [Documentation](docs/README.md)

## Features

**Write**
- Rich documents and Markdown: slash commands, callouts, tables, LaTeX math,
  Mermaid diagrams, `[[wikilinks]]`, backlinks, an inline calculator, embedded
  pages (`![[page]]`), and HTML preview.
- Run code blocks inline (Python, JavaScript, TypeScript, Java, C/C++, Rust,
  Go, Dart, Ruby, PHP, Swift, Shell) with output and timing.
- Multiple cursors, Format Painter, per-note image storage, and Linux PDF
  export/printing.

**Organise**
- Folders with pinning, independent sorting, document/folder locking, `.zip`
  export, and non-destructive conflict resolution.
- An interactive knowledge graph (global and 1-hop/2-hop local) with `#tag`
  filtering and one-click navigation.
- Excalidraw-compatible whiteboards (`.excalidraw`) and plain SQLite databases
  with typed columns, filters, sorting, and note relations.

**Own your data**
- Local-first files in `~/Documents/Kiku Notes` or any folder you open.
- Free bring-your-own Cloudflare sync (Worker + Durable Objects / D1) with
  QR-code device pairing.
- One-click Kiku Publish: turn any folder into a responsive static site on
  your own Cloudflare account, with optional passcode protection.

**AI, on your terms**
- Ask Notes chat with citations, local (Ollama) or cloud providers (OpenAI,
  Anthropic, Google Gemini, Groq, OpenRouter, custom endpoints), and
  voice-to-notes dictation via local Whisper.
- Bundled `kiku-cli`, an MCP server, and an installable Agent Skill — made for
  people and agents to work together.

**Fast**
- Hardware-accelerated GPUI 0.3 rendering, ~33 ms typing latency, non-blocking
  background autosave, and smooth million-character documents.

## Installation

Install on **macOS** via Homebrew (clears Gatekeeper quarantine and links
`kiku-cli` automatically):

```bash
brew install --cask iad1tya/kiku/kiku
```

For **Windows** and **Linux**, use the download buttons above or grab the
latest installer from [Releases](https://github.com/iad1tya/Kiku/releases/latest).

## Bring-your-own Cloudflare sync

1. Open **Settings › Sync** in Kiku and click **Deploy to Cloudflare**
   (or see [cloud/README.md](cloud/README.md)).
2. In your Cloudflare dashboard (**Workers & Pages › `kiku-sync`**):
   - Copy your Worker URL from **Overview** (or **Settings › Domains & Routes**,
     e.g. `https://kiku-sync.yourname.workers.dev`).
   - Add a `SYNC_TOKEN` secret under **Settings › Variables and Secrets**.
3. Paste your Worker URL and `SYNC_TOKEN` in **Settings › Sync**, then toggle
   folders on or click **Restore**.

## CLI & AI agent

Install the Agent Skill, or link `kiku-cli` from
**Settings › Agent › Install Command**:

```bash
npx skills add iad1tya/Kiku
```

```bash
kiku-cli ls
kiku-cli find "meeting"
kiku-cli read "Kiku Notes/My Note"
```

See [skills/kiku/SKILL.md](skills/kiku/SKILL.md) for the full agent interface.

## Building from source

Requires the Rust toolchain from [rust-toolchain.toml](rust-toolchain.toml),
plus the Xcode Metal Toolchain on macOS, Wayland/X11/Vulkan dev libraries on
Linux, or MSVC + Windows SDK on Windows. See [CONTRIBUTING.md](CONTRIBUTING.md)
for platform setup.

```bash
# Build & run
cargo build --release -p kiku -p kiku_cli
cargo run --release -p kiku

# Run tests
cargo test -p fdl_core
cargo test -p kiku_cli
```

## Community & support

- **Questions and ideas:** [GitHub Discussions](https://github.com/iad1tya/Kiku/discussions)
- **Bugs and feature requests:** [GitHub Issues](https://github.com/iad1tya/Kiku/issues)
- **Updates:** [@useKikuApp on X](https://x.com/useKikuApp)
- **Support development:** [support.iad1tya.cyou](https://support.iad1tya.cyou)

Please read [SUPPORT.md](SUPPORT.md) before opening an issue, and
[SECURITY.md](SECURITY.md) for reporting vulnerabilities privately.

## Contributing

Contributions are welcome. Start with [CONTRIBUTING.md](CONTRIBUTING.md) and
the [Code of Conduct](CODE_OF_CONDUCT.md).

## License & acknowledgments

- Licensed under the [MIT License](LICENSE). Third-party components are listed
  in [THIRD_PARTY.md](THIRD_PARTY.md).
- Built upon [@s1dashu](https://github.com/s1dashu)'s
  [s1dashu/quiet-md](https://github.com/s1dashu/quiet-md) — thank you for
  making this project possible.
