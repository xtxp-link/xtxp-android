# xtxp-android

A native Android app for [XTXP](https://xtxp.link): drag and drop the elements
of a shared XML document (an SVG drawing, first), local first.

The phone keeps its own session of the document (decision 17), stored on the
device, so everything works with no network. WorkManager merges it with the
remote sessions it trusts, both ways, by Yjs sync with a y-sweet-compatible
host; while the app is on screen it also holds a WebSocket open to its first
remote, so edits stream both ways as they're made. The default host is the
[xtxp-worker](https://xtxp-worker.campey.workers.dev). Out of the box
it edits `xtxp-logo`, the document at https://xtxp-worker.campey.workers.dev/d/xtxp-logo/.
A remote can be added as `host/doc@session`, as the worker's page URL, or
without `@session`, which means `@main`.

## The `< + >` bar

| Part | Tap | Spec |
| --- | --- | --- |
| `‹` Online | Goes offline: no merging either way. The part turns into a pause sign, and the local changes waiting to merge are listed under the bar. Tap the pause sign to come back online. | A [paused queue](https://xtxp.link/spec/sessions/): a session whose automatic merge is off |
| `+` Merge | Merges with every remote now, both ways, online or offline. Shows how many local changes are waiting. | Releasing a paused queue is an ordinary merge; the host admits whole sessions (decision 19) |
| `Remotes ›` | Lists the sessions this one trusts, as `{host}/{path}@{session}`, with when each last merged or why it failed. Add or remove one there. | Trust between sessions drives automatic merges (decision 16) |

## The drawing

Under the bar, the drawing fills the screen. It is rendered by the system WebView (so CSS in the
SVG, such as the logo's custom properties, renders as in a browser). Touch an
element to select it, and drag to move it. While the finger is down the
element's new `transform` streams out about 15 times a second, so the
browser and other muppets follow the drag as it happens; the step where the
finger lifts is saved as the last word. A selected element shows
a box with a scale handle on each corner (scales evenly, about the opposite
corner) and a rotate handle above it (about the box's centre, snapping to
15° steps). Every drag writes the element's whole `transform` as
`translate() rotate() scale()`, and streams the same way. One drag is one
pending change. Tap an empty spot to clear the selection. Orbit also writes the
transforms of the logo's three moving parts, so on those the last writer wins.

The ⋮ button in the top right opens other views of the document: **View
source** (its XML in canonical form, selectable) and **Elements** (a list
of the elements; tap one to edit its attributes and text, saved as one
edit). Back returns to the drawing.

## Demo

The app follows the same `xtxp-logo` that the CLI muppets and the browser
page at https://xtxp-worker.campey.workers.dev/d/xtxp-logo/ edit, live while
it's on screen.
In the background WorkManager takes over.

1. **Get the APK.** Open the latest green CI run on `main`, download the
   `xtxp-debug-apk` artifact, and unzip it to get `app-debug.apk`.
2. **Install it.** On a phone: enable USB debugging, then
   `adb install -r app-debug.apk` (or copy the APK to the phone and open it,
   allowing installs from that app). On a Mac, the Android Studio emulator
   (any arm64 image, API 26+) takes the same `adb install`, or a drag of the
   APK onto its window.
3. **Show it.** To put a real phone on the shared screen, mirror it with
   [scrcpy](https://github.com/Genymobile/scrcpy) (`brew install scrcpy`, then
   `scrcpy`).
4. **Script.** Open the worker page in a browser next to the phone. Drag a
   part of the logo on the phone, or turn it with its rotate handle: the
   browser follows as you drag. Edit from the browser or the CLI: the phone
   follows. Tap `‹` to go offline, drag a few things (they're listed under
   the bar as pending, and the browser doesn't move), then tap `+`: the queue
   merges and the browser catches up.

The first open downloads the whole document history, which can take a few
seconds on a long-lived `xtxp-logo`; open the app once before going live.

## Layout

| Path | What it is |
| --- | --- |
| `rust/` | `xtxp-mobile`: the muppet for the app. Xmesh and `xtxp-wire` from [xtxp-rs](https://github.com/xtxp-link/xtxp-rs) (pinned to one commit), the phone's session on disk, moves, edits, pending changes, remotes, one blocking sync per remote, and `follow`, which streams with the first remote over one open WebSocket. Exposed to Kotlin with UniFFI. |
| `core/` | A plain JVM Kotlin build: the generated bindings, `Document` (the session as a `StateFlow`), and the bar and drop logic. Its tests load the muppet built for your machine. |
| `app/` | The Compose app: the bar, the drawing (a WebView, `assets/drawing.html`, with the selection handles), the source and element views, the remotes sheet, the live follow while on screen, and `SyncWorker`. |

## Build

You need the Android SDK and NDK, a JDK 17+, and Rust from [rustup](https://rustup.rs)
(Homebrew's Rust can't add Android targets):

```sh
rustup target add aarch64-linux-android x86_64-linux-android
cargo install cargo-ndk
cd rust && cargo test && cd ..
./gradlew -p core test
./gradlew :app:installDebug
```

`cargo-ndk` finds the NDK through `ANDROID_NDK_HOME`, or the newest one under
the SDK's `ndk/` folder. CI builds a debug APK for every pull request and
every push to `main`, and attaches it to the run.

To try it against a local worker (`scripts/try-worker.sh` in xtxp-rs), add the
remote `http://10.0.2.2:8787/xtxp-logo@main` from the emulator.

## Not yet

- **Streaming in the background, or from every remote.** On screen the app
  streams with its first remote only; other remotes, and the app in the
  background, merge after every change and every 15 minutes (WorkManager's
  shortest period).
- **One-way trust.** Every remote is trusted both ways; the arrows in the
  spec's diagram aren't settable yet.
- **Admission.** y-sweet and the worker accept every connection, so a merge
  is never refused (decision 25 lists this gap).
- **Adding, deleting or reordering elements.** The muppet can reorder
  (a move is a delete plus a copy, decision 20), but the app doesn't offer it.
- **One document**, `xtxp-logo`. Only `@main` exists on today's hosts.

## Licence

Copyright 2026 David Campey.

Licensed under the Apache License, Version 2.0. See [LICENSE](LICENSE), or
<https://www.apache.org/licenses/LICENSE-2.0>. Unless you explicitly state
otherwise, any contribution you intentionally submit for inclusion is licensed
under the same terms, as section 5 of the licence says.
