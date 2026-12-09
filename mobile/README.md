# Kubuno Drive - mobile app

The Android and iOS app of Kubuno Drive, written in Rust with Kubuno views (`.kbview`), and laid out like the
desktop app (`../desktop`): one Cargo workspace (`Cargo.toml`), one folder per role.

```
mobile/
├── Cargo.toml                                    the mobile Cargo workspace
├── common/kubuno-drive-mobile-common/      the complete app, portable
│   ├── src/views/*.kbview                        the screens, edited in Visual Studio
│   └── examples/render_views.rs                  render the screens to PNG, no device needed
├── android/kubuno-drive-mobile-android/    the APK's entry point (package com.kubuno.drive, launcher icon)
└── ios/kubuno-drive-mobile-ios/            the iOS app's entry point
```

The screens are rendered by the **shared Kubuno mobile renderer** and run by the **shared Android / iOS shells** -
both in the core repository (`core/mobile`), common to every module's mobile app. This repository holds the
Kubuno Drive app only.

In Visual Studio the projects are in the module's solution, under `Mobile/Common`, `Mobile/Android` and
`Mobile/iOS`.

## Migration status

This app is the Visual Studio (Kubuno views) migration of the module's Kotlin/Jetpack Compose app, which lived in
`mobile/` before this layout and stays in the git history as the functional reference. The screens are converted;
sign-in, browsing (sort, breadcrumbs), preview (images, text), upload, create/rename/move/star/trash, search, recent, favourites, trash, transfers and sharing by link are ported and tested against a mock server.

Platform services (shared `kubuno-mobile-platform`): the file picker (`set_picker` -> `picker::pick_files`, several files), saving a downloaded file (`set_save_hook` -> `export::save_file`) and the clipboard (`set_clipboard_hook`) are wired in `common/.../platform.rs`, installed by `setup`. On Android the picker needs the Java glue (`KubunoActivity`): the Android crate already carries the cargo-apk metadata and `android/build-apk.sh` (finds the shell crate through `cargo metadata` and builds the APK with the glue), but they only take effect once the app pins a core tag that contains the glue (`mobile-v0.1.3-alpha`, not published yet); until then the picker reports unavailable on Android.

Not ported yet: the local offline database, the outbox and delta sync, automatic upload, offline pinning, the settings screen, the grid layout, and the share sheet / "open with" for downloaded files.

## Build

The shared mobile crates come from `kubuno/core` by git tag (`mobile-v*`), so this repository builds on its own.

```bash
# Portable app: tests, and the screens rendered to PNG files (any OS).
cargo test -p kubuno-drive-mobile-common
cargo run  -p kubuno-drive-mobile-common --example render_views -- <font.ttf> <out-dir>

# Android APK (needs the Android SDK + NDK and cargo-apk).
cd android/kubuno-drive-mobile-android && cargo apk build --target x86_64-linux-android

# iOS (on a Mac with the iOS SDK).
cargo build -p kubuno-drive-mobile-ios --target aarch64-apple-ios-sim
```
