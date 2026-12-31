# wry 0.58.2 with one change

A copy of [wry](https://github.com/tauri-apps/wry), the window library under Tauri
(`MIT OR Apache-2.0`), used on Linux through `[patch.crates-io]` in `src-tauri/Cargo.toml`.

**Why:** WebKitGTK empties its caches only when a page holds 1 GB, so an Acorn that is used
all day grew and grew. WebKit has a setting for this, but takes it only while its context is
created, and wry creates that without asking.

**The change:** `src/webkitgtk/web_context.rs` passes `MemoryPressureSettings`. Search for `Acorn:`.
Examples, tests and their dependencies are left out of `Cargo.toml`.

**When Tauri wants a newer wry:** the test `webkit_empties_its_caches` fails. Copy the new version
here and make the change again, or drop this folder if wry lets apps set it by then.
