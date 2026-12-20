# Contributing to Kiku

Thank you for your interest in contributing to **Kiku**! We welcome bug reports, feature suggestions, documentation improvements, and pull requests.

---

## Development Setup

1. **Fork and clone** the repository:
   ```bash
   git clone https://github.com/iad1tya/Kiku.git
   cd Kiku
   ```
2. **Install Rust** using the version specified in [rust-toolchain.toml](rust-toolchain.toml).
3. **Platform dependencies**:
   - **macOS**: Install Xcode and the Metal Toolchain (`xcodebuild -downloadComponent MetalToolchain`).
   - **Linux**: Run [scripts/linux-deps.sh](scripts/linux-deps.sh) to install Wayland/X11, Fontconfig, and Vulkan packages.
   - **Windows**: Install Visual Studio Build Tools with the C++ desktop workload and Windows SDK.

---

## Building & Testing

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

---

## Pull Request Guidelines

- Keep pull requests focused on a single bug fix or feature.
- Add or update tests in `crates/core`, `crates/cli`, or `cloud/test` for behavioral changes.
- Run `cargo test` and ensure there are no new compiler errors before opening a PR.
- Follow the existing code style and module structure (see [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md)).
- Do not commit temporary files (`.DS_Store`, `target/`, `node_modules/`, `__pycache__/`).

---

## Code of Conduct

All contributors are expected to follow our [Code of Conduct](CODE_OF_CONDUCT.md).
