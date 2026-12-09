## v1.0.1

### Highlights
- **Free Cloudflare D1 Sync & `SYNC_TOKEN` Auth**:
  - Removed the R2 subscription and Google OAuth Client ID requirements from the self-hosted `cloud/` Worker by storing blobs in D1 and authenticating with a simple `SYNC_TOKEN` secret.
  - Added automatic D1 schema migration on Worker startup so 1-click **Deploy to Cloudflare** works with zero manual CLI steps.
  - Added **Sync Token** and scheme-less **Custom Sync Server URL** normalization in **Settings › Sync**.
- **UI & Stability Improvements**:
  - Redesigned **Settings › Trash** to match the centered Settings layout.
  - Styled **Settings › Agent** skill and CLI commands inside bordered code boxes.
  - Fixed repeated macOS Keychain prompts when access is denied, skipped `guides/` fallback on startup, and removed the sidebar changelog card.

## v1.0.0

### Highlights
- **Simplified Settings & Sync**:
  - Defaulted interface language to English and simplified **Settings › General**.
  - Streamlined **Settings › Agent** to focus on the `kiku` skill and `kiku-cli`.
  - Redesigned **Settings › Sync** around **Bring-Your-Own Cloudflare Worker** with a **Custom Sync Server URL** preference and a one-click **Deploy to Cloudflare** guide.
- **Open-Source Documentation**:
  - Added `README.md`, `LICENSE`, `CONTRIBUTING.md`, `CODE_OF_CONDUCT.md`, `SECURITY.md`, `CHANGELOG.md`, and GitHub issue/PR templates.
