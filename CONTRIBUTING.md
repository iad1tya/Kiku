# Contributing to Kiku

Thank you for your interest in contributing to Kiku. Bug reports, feature
suggestions, documentation improvements, and pull requests are all welcome.

- **Questions and ideas:** [GitHub Discussions](https://github.com/iad1tya/Kiku/discussions)
- **Bugs and feature requests:** [GitHub Issues](https://github.com/iad1tya/Kiku/issues/new/choose)
- **Security issues:** follow [SECURITY.md](SECURITY.md) — never a public issue.
- **Updates:** [@useKikuApp on X](https://x.com/useKikuApp)

## Development setup

1. **Fork and clone** the repository:

   ```bash
   git clone https://github.com/iad1tya/Kiku.git
   cd Kiku
   ```

2. **Install Rust** using the version specified in
   [rust-toolchain.toml](rust-toolchain.toml).

3. **Platform dependencies:**

   - **macOS:** Install Xcode and the Metal Toolchain
     (`xcodebuild -downloadComponent MetalToolchain`).
   - **Linux:** Run [scripts/linux-deps.sh](scripts/linux-deps.sh) to install
     Wayland/X11, Fontconfig, and Vulkan packages.
   - **Windows:** Install Visual Studio Build Tools with the C++ desktop
     workload and Windows SDK.

## Building & testing

```bash
# Run core document engine tests
cargo test -p fdl_core

# Run CLI and integration tests
cargo test -p kiku_cli

# Run web sync tests
cargo test -p kiku_web_sync

# Build the desktop app and CLI
cargo build --release -p kiku -p kiku_cli
```

If you modify `cloud/`, also run:

```bash
cd cloud
npm install
npm test
npm run typecheck
```

## Pull request guidelines

- Keep pull requests focused on a single bug fix or feature, and link the
  issue they address.
- Add or update tests for behavioural changes.
- Run the relevant test suites above and make sure there are no new compiler
  errors before opening a PR.
- Follow the existing code style and module structure. Read [AGENTS.md](AGENTS.md) and
  [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md) before large changes.
- Include before/after screenshots for UI changes. The PR template is
  strict: PRs and issues that do not follow it are closed automatically
  and reopened once the description is fixed.
- Do not commit temporary files (`.DS_Store`, `target/`, `node_modules/`,
  `__pycache__/`) or any tokens, keys, or private notes.

## Reporting bugs

Use the bug report template and include your Kiku version
(**Settings › About**), operating system and version, install method, steps to
reproduce, and screenshots or logs where they help. Never paste sync tokens or
API keys into an issue.

## Code of Conduct

All contributors are expected to follow our
[Code of Conduct](CODE_OF_CONDUCT.md).
