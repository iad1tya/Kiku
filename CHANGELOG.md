## v1.0.7

### Highlights
- **Inline Code Block Runner**:
  - Added a **Run** button (with play icon) to code block headers for **Java**, **Python**, **JavaScript**, **TypeScript**, **Bash/Zsh/Sh**, **C**, **C++**, **Rust**, **Go**, **Dart**, **Ruby**, **PHP**, and **Swift**.
  - Executes in a temporary directory on a background thread with a 15-second timeout and renders an inline **Output** panel below the code block with `stdout`, `stderr` (highlighted on error), execution time (`ms`), **Copy**, and **Clear** (`×`).
- **Sync, Agent, AI Capabilities, Publish & Knowledge Graph Polish**:
  - **Settings › Sync**: Removed the legacy `Kiku account | Your own server` chooser, removed `"Servers connected before"` and disconnected banners, removed the cloud icon next to the server URL, laid out the setup card cleanly left-to-right, and always show the pairing QR code in **Add Device**.
  - **Settings › Agent**: Moved the `kiku-cli` install status/button row below the command block and converted **Show opened documents on** into a dropdown menu.
  - **Settings › AI Capabilities**: Merged **Chat with Notes (Local LLM)** directly into the **API Provider › Sources** card when **Local (Ollama)** is selected, and removed the status pill next to **Ollama**.
  - **Kiku Publish & Settings › Published**: Fixed Cloudflare Workers Static Assets passcode gating (`run_worker_first: true` in `wrangler.jsonc`, preserving `passcode_hash` on republish), removed Custom Domain input, resized **Options**, removed `Remove`/`Live` badges, and replaced the `Locked` badge with a lock icon.
  - **Knowledge Graph & About**: Switched Knowledge Graph to a cohesive purple palette, pre-settled layout physics to eliminate startup jitter, added a 4px click-vs-drag threshold, and capitalized **Project Page** in **Settings › About**.
  - **Engineering Rules**: Added a strict rule in `AGENTS.md` protecting Kiku's Sync and Publish workflows during upstream ports.

## v1.0.6

### Highlights
- **Kiku Publish (Cloudflare Workers Static Assets) Upgrades**:
  - Added collapsible **Options…** panel in the Publish modal: custom **Worker slug**, **Custom domain** route (`wrangler.jsonc`), **Passcode protection** (`worker.js` gate with HTTP-only cookie, Basic Auth, constant-time compare, and SHA-256 hash storage), **Default theme** (`Auto` / `Light` / `Dark`), **Hide from search engines** (`noindex` meta tag + `public/robots.txt`), and **Keep live in sync** (`auto_republish`).
  - Added **incremental asset uploads** (`.kiku-asset-hashes.json` tracking `size:mtime`) so unchanged `.assets/` are skipped on rebuild, reporting cached counts and total bundle size.
  - Added **draft / unlisted filtering** (skips notes marked `published: false`, `draft: true`, or `unlisted: true`).
  - Upgraded **Settings › Published** with live Cloudflare token verification (`cf_verify_token`), **Active / Invalid** status, expiration info, **Verify** and **Rotate Token** actions, and site badges (`Live`/`Local`, `Locked`, `Private`, `Live Sync`) with custom domain, size, and relative timestamp.
- **Self-Hosted Cloudflare Sync & Branding Polish**:
  - Added **One-Token Shared Setup** messaging across Sync and Kiku Publish so a single Cloudflare API token covers both workflows.
  - Added a live connection status dot next to the server hostname in **Settings › Sync**.
  - Cleaned up remaining leftover legacy wording (`quiet-sync` / `quiet.md` / `QUIET_KEY`) in Sync UI copy and replaced realistic-looking placeholder key strings in gallery samples.

## v1.0.5

### Highlights
- **AI Capabilities (Local & Cloud)**:
  - Added **Settings › AI Capabilities** with automatic hardware detection (CPU, cores, RAM, free disk) and recommended local models for both **Chat with Notes** (Ollama) and **Voice-to-Notes** (Whisper).
  - Added **Custom Local Models**: automatically detects extra Ollama models installed on your device, and lets you pick any local Whisper GGML `.bin` file for Voice-to-Notes.
  - Added optional **Cloud API Providers** (**OpenAI**, **Anthropic**, **Google Gemini**, **Groq**, **OpenRouter**, and **Custom** OpenAI-compatible endpoints) with masked API key storage (`ai_api_keys.json`, `0o600`).
  - Added **Ask Notes** right-side panel with persistent multi-session chat history (`ai_chat_sessions.json`), **New Chat** & **Chat Sessions** switcher, per-session delete, **Clear All Chats** in Settings, Markdown formatting, clickable source note citations, and `Enter`-to-send.
  - Added **Voice-to-Notes** toolbar dictation with live pulsing recording pill, inline Markdown insertion at the cursor, and structured heading/bullet formatting.
  - Added live download progress bars with cancel (`×`) support for Ollama and Whisper model downloads.
- **GPUI 0.3 & Editor Upgrades**:
  - Upgraded to **GPUI 0.3**, **GPUI Kit** controls, `resvg 0.49`, and background autosave for lower typing latency and smooth long-document editing.
  - Added **Multiple Cursors** (`⌥`-click, `⌘D`, `⇧⌥`-drag), **Format Painter** (`⌃⌘⇧C` / `⌃⌘⇧V`), **Embedded Pages** (`![[page]]` live transclusion), **HTML Preview & Live HTML Blocks**, **Pictures Follow Pages** (`<page>.assets`), and **PicGo / PicList** image hosting.
  - Added **Document & Folder Locking**, **Export Folder as `.zip`**, **Per-Folder Pinning & Sorting**, **Non-Destructive Conflict Bar**, **Markdown Comment Sidecars**, **Appearance › Fallback Font**, and **Linux PDF Export & Printing** (WebKit).
  - Added `kiku-cli render` and `kiku-cli window` subcommands, bounded image decode cache, virtualized changelog scrolling, and **Convert to Kiku** branding cleanup across the app and CLI.

## v1.0.4

### Highlights
- **Settings › Published (Cloudflare Site Management)**:
  - Added a dedicated **Published** section below **Sync** in Settings to manage all exported and live Cloudflare Workers sites.
  - Integrated Cloudflare REST API (`cf_list_workers`, `cf_delete_worker`) to automatically list all `kiku-*` Workers on your saved Cloudflare API token, refresh on demand, open live URLs, preview/reveal local exports, and **Unpublish** directly from Cloudflare.
  - Persists published site metadata in `~/.kiku/published.json` and discovers existing exports in `~/Documents/Kiku Published/`.
- **Kiku Publish Modal Improvements**:
  - Pre-populates live URL, page/asset counts, and scannable QR code when opening Publish on an already-deployed folder, and updates the primary action button to **Republish**.
  - Added `find_npx()` PATH resolution across Homebrew, Volta, fnm, and nvm so 1-Click Publish works seamlessly when launched from macOS Finder/Dock.
  - Polished the deploying progress card with a clear status subtitle.
- **Sync Banner**:
  - Added a top-right `×` close button to dismiss the `"Waiting for another device to allow"` banner.

## v1.0.3

### Highlights
- **1-Click Kiku Publish (Cloudflare Workers Static Assets)**:
  - Fixed folder key resolution (`Store::top_path`) and stale `public/` cleanup so publishing any folder exports and deploys the exact selected folder.
  - Added one-time Cloudflare API token persistence (`~/.kiku/publish_token`, `0o600`) with a **Change** toggle, neutral progress spinner, friendly bordered error cards, and a scannable QR code in the Publish modal.
  - Redesigned the exported static site with a minimal Notion-style layout: collapsible subfolder tree, natural numeric-aware sorting (`A–Z` / `Z–A`), `⌘K`/`/` search filtering, breadcrumb topbar, Previous/Next page navigation, copy-code buttons, and smartphone-optimized drawer & typography.
- **Knowledge Graph**:
  - Fixed zoom/pan coordinates using exact canvas bounds, added smooth cursor-anchored scroll zooming (`15%`–`400%`), `fit_to_view()` on open and **Fit**, zoom percentage readout, and `drag_moved` tracking so dragging a node does not accidentally open it.
- **Cloudflare Sync & Settings Polish**:
  - Removed E2EE UI from self-hosted Cloudflare Sync, removed the leading cloud icon from the server URL, and always display the pairing QR code in **Add a device**.
  - Prevented repeated macOS Keychain prompts after denial.
  - Redesigned **Settings › General** profile picture with a hover edit overlay, polished **Settings › Agent** bordered `kiku-cli` code boxes (removing leftover `Quiet` references), and added a footer divider in the folder sidebar.

## v1.0.2

### Highlights
- **Privacy & Telemetry Removal**:
  - Completely removed all anonymous usage statistics and telemetry endpoints from the desktop app, `kiku-cli`, MCP server, and **Settings › Network & Privacy**.
  - Removed Chinese text from the macOS `NSDocumentsFolderUsageDescription` permission prompt.
- **Cloud Sync & Storage Upgrades**:
  - Updated Cloudflare Worker and client storage quota from **2 GB** to **5 GB** to match Cloudflare D1's Free Tier.
  - Restored **Manage Storage** with a color-coded **Storage by file format** bar (Notes/Docs, PDF, Word/Text, Images & Media, Trash, Version History) and per-folder **Restore** + **Delete Permanently…** controls.
  - Replaced **Sync All Folders** with **Restore** (restores soft-deleted cloud libraries, downloads cloud-only folders, and syncs local folders while skipping matching files) and added a top-right **Refresh** icon button.
  - Fixed cloud folder discovery when a previously linked folder is closed locally, added green **✓** sync indicators on synced folders and cloud files, and displayed local note/asset/Trash counts per folder.
  - Updated **Settings › Sync** and `README.md` with clear instructions for both first-time 1-click deploys and already-deployed Workers.
- **In-App Updater & About Page**:
  - Added a dedicated two-line update download progress bar (`XX% · X.X MB / Y.Y MB`) in **Settings › About**.
  - Enabled silent background update checking and downloading on launch and window focus when connected to the network.
  - Replaced **Getting started** in **Settings › About** with a **Buy Me a Coffee** (`buymeacoffee.com/iad1tya`) link below **Project page**.
