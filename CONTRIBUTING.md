# Contributing to WeWill VBAN

Thank you for helping improve **WeWill VBAN**!

## Development Setup

- Windows 10 / 11 (x64)
- [Rust (stable MSVC toolchain)](https://rustup.rs/) + Visual Studio C++ Build Tools
- Optional: [Inno Setup 6](https://jrsoftware.org/isinfo.php) to compile the installer locally
- Optional: Elgato Stream Deck or HotSpot / Redragon StreamDock to test plugin actions

### Local Build

```powershell
# Run unit & integration tests (desktop app + Stream Deck plugin)
cargo test --workspace --no-fail-fast

# Build release binaries (target\release\WeWillVBAN.exe & WeWillVbanPlugin.exe)
cargo build --release --workspace

# Build release bundle (Setup.exe, Portable ZIP, .streamDeckPlugin, SHA256SUMS.txt)
.\scripts\package-release.ps1 -Version "1.0.0"
```

## Debug Logging

- Desktop app startup log: `%APPDATA%\WeWillVBAN\startup.log`
- Full Editor loopback server debug log: disabled by default; set `WEWILL_DEBUG=1` to enable `%APPDATA%\WeWillVBAN\editor_debug.log`.

## License Reminder (MPL-2.0)

By submitting a pull request, you agree that your contributions to existing files are licensed under the **Mozilla Public License Version 2.0 (MPL-2.0)**. New independent files should clearly indicate their license header.
