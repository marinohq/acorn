# Installers and packaging

How Acorn is packaged on each platform, and what to do before the first public release.

## Names

The product is **Acorn**: that is what the logo, the window and the commands (`acorn`, `acorn-tui`) say. It installs as **Acorn SSH**, because other software is already called Acorn: an image editor on macOS (also `Acorn.app`) and a JavaScript parser (the Debian package `acorn`). The app ID is `io.github.marinohq.Acorn`. Don't change it after the first release: the look and layout settings are stored under it.

## What gets built

`pnpm bundle` (in `apps/desktop`) builds the installers for the OS it runs on. The configuration lives in `apps/desktop/src-tauri/tauri.conf.json`, plus `tauri.bundle.conf.json`, which puts `acorn-tui` inside. The app needs `acorn-tui` next to it to open servers in your own terminal; `pnpm tauri build` alone leaves it out.

| Platform | Output | Details |
|---|---|---|
| Windows | `Acorn.SSH_<version>_x64-setup.exe` | One NSIS installer (binary: `acorn.exe`). It installs per user into `%LOCALAPPDATA%`, so there's no admin prompt, and adds Start-menu and uninstall entries. If WebView2 is missing (rare on Windows 10/11) it downloads it during setup. `acorn-tui.exe` is installed next to it, not as a separate download. |
| macOS | `Acorn SSH.app`, `Acorn.SSH_<version>_universal.dmg` | With `--target universal-apple-darwin`, one app (binary: `acorn`) runs natively on Apple silicon and Intel. Needs macOS 10.15 or later. `acorn-tui` is inside the app (`Acorn SSH.app/Contents/MacOS/acorn-tui`), not a separate download. |
| Linux | `.AppImage`, `.deb`, `.rpm`, optional `acorn-tui-<version>-<x86_64 or aarch64>-unknown-linux-gnu.tar.gz` | Each for Intel/AMD and for 64-bit ARM, such as a Raspberry Pi 4 or 5 with a 64-bit system. Desktop packages (binaries: `acorn` and `acorn-tui`, both in `/usr/bin` with the .deb and .rpm) need WebKitGTK 4.1 and glibc 2.35 or newer (Ubuntu 22.04+, Debian 12+, Fedora 37+; `ldd --version` shows yours). An optional standalone `acorn-tui` tarball is published for Linux only. |

The logo, the app icon and the mascot are in [`docs/assets/brand`](assets/brand), each as SVG and PNG, all drawn from [`brand-sheet.jpg`](assets/brand/brand-sheet.jpg). They are traced, so they stay sharp at any size and have no background.

Icons for every platform come from one source, `apps/desktop/src-tauri/icons/source.svg`. To change the icon, edit that file and run:

```sh
cd apps/desktop && pnpm tauri icon src-tauri/icons/source.svg --ios-color "#dda58a"
```

That regenerates `.ico` (Windows), `.icns` (macOS), the PNG sizes, and the Android and iOS launcher icons.

## Where your data lives

The vault is one encrypted SQLite file:

| OS | Path |
|---|---|
| Windows | `%APPDATA%\acorn-ssh\vault.db` |
| macOS, Linux | `$XDG_DATA_HOME/acorn-ssh/vault.db`, or `~/.local/share/acorn-ssh/vault.db` |

Set `ACORN_VAULT_DB` to use a different file, for example from a portable USB drive. Uninstalling never deletes the vault.

## Release builds in CI

`.github/workflows/release.yml` builds all three platforms on native GitHub runners:

- **Push a tag** such as `v0.1.0`. It has to be the version in `Cargo.toml`, `apps/desktop/src-tauri/Cargo.toml` and `apps/desktop/package.json`; `tools/version.sh` checks that: the installers, optional Linux `acorn-tui` tarball, `SHA256SUMS.txt`, CycloneDX SBOMs (`sbom-rust-desktop.cdx.json`, `sbom-rust-tui.cdx.json`, `sbom-frontend-licenses.json`), and SLSA build provenance attestations are attached to a **draft** GitHub release. Nothing is public until a maintainer opens the draft and clicks **Publish**.
- **Run it manually** (Actions → release → Run workflow): the installers, checksums, and SBOMs are uploaded as run artifacts for 14 days. No release is created.

Linux packages run on the system they were built on and on newer ones, not on older ones. The workflows therefore build them in an Ubuntu 22.04 container, and `tools/linux-needs.sh` fails if one needs more. A package you build yourself needs at least your own system.

Installers can't be cross-compiled reliably (WebView2, codesign and AppImage tooling are OS-specific). Use the workflow, or build on each OS.

## Updates

Acorn can replace itself when it runs as an AppImage, from the Windows installer, or from the macOS app. A `.deb`, an `.rpm` and a build of your own are updated the way they were installed; Acorn only says that there is a newer version.

It looks for one only when the user asks, in **Appearance → About**. This needs the public key `apps/desktop/src-tauri/update.pub`, which is built into the app. Without that file the app builds as well, but shows only a link to the releases page. How the key is made and used: [How releases are signed](release-signing.md).

## Code signing (before the first public release)

What costs nothing:

- **Linux:** needs no certificate. Every release has checksums and build provenance. To check a file you downloaded: `gh attestation verify <file> --repo marinohq/acorn`. Without GitHub's list, add `--bundle provenance.intoto.jsonl`, which is part of the release.
- **macOS:** the app is signed ad hoc (`signingIdentity: "-"`). Without that, macOS can call a download "damaged". It still blocks the first start: the user opens **System Settings → Privacy & Security** and chooses **Open Anyway**.
- **Windows:** [SignPath Foundation](https://signpath.org/terms) signs open-source projects for free, with its own name as the publisher. It asks for a project that has already been released, a code signing policy on the home page and multi-factor sign-in for everyone on the team. So the first release is unsigned, and SmartScreen shows "Windows protected your PC": **More info → Run anyway**.

A paid certificate removes the macOS step. An `APPLE_SIGNING_IDENTITY` in the environment replaces the ad-hoc signature. To sign with your own:

- **macOS:** you need an Apple Developer ID. Add `APPLE_CERTIFICATE`, `APPLE_CERTIFICATE_PASSWORD`, `APPLE_SIGNING_IDENTITY`, `APPLE_ID`, `APPLE_PASSWORD` and `APPLE_TEAM_ID` as repository secrets, and pass them to the `env` of the step that builds. Tauri then signs and notarizes. See [Tauri: macOS code signing](https://v2.tauri.app/distribute/sign/macos/).
- **Windows:** use an OV/EV certificate or Azure Trusted Signing, and set `bundle.windows.signCommand` or the certificate thumbprint. See [Tauri: Windows code signing](https://v2.tauri.app/distribute/sign/windows/).

Don't add empty signing secrets. Tauri treats a set-but-empty `APPLE_CERTIFICATE` as a certificate to import, and the build fails.

## Mobile

Android and iOS apps are planned but don't exist yet.

The terminal is the hard part on phones. Web-view terminals (xterm.js in a WebView, which is what Tauri Mobile would give us) fight the on-screen keyboard: IME composition breaks, the viewport gets clipped, and touch selection is unreliable. So the mobile apps will use native UI over the same Rust core through `crates/core-ffi`:

- **Preferred:** SwiftUI with SwiftTerm on iOS, and Jetpack Compose with Termux's terminal-view on Android.
- **Alternative:** a single Flutter codebase with `xterm.dart`.

Each will ship as one store package (an `.ipa` via TestFlight/App Store, and an `.aab`/`.apk`). The launcher icons are already in `apps/desktop/src-tauri/icons/android` and `…/ios`.
