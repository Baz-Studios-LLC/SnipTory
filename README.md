# SnipTory

<img src="assets/sniptory.png" alt="SnipTory app icon" width="96">

**Capture. Recall. Paste.** A local screenshot history and clipboard utility for Windows, macOS, and Linux, built by Baz Studios.

Capture a screenshot, find it again in a visual history, and copy it into your next conversation or document. SnipTory keeps screenshots and clipboard contents on your computer. Built with Rust and Slint; source code is MIT licensed.

## What it does

- **Capture screenshots** with keyboard shortcuts and region selection.
- **Find past captures** in a persistent visual gallery with thumbnail previews.
- **Copy and paste again** from History; automatic paste-back is available on Windows and permission-dependent on macOS. Linux uses manual paste.
- **Keep captures organized** with a configurable save folder, original-image viewing, and deletion controls.
- **Record GIFs on Windows.** New GIF recording is not yet available on macOS or Linux.

## Download and install

**[Get the latest release →](https://github.com/Baz-Studios-LLC/SnipTory/releases/latest)**

Open the release's **Assets** section and choose the file for your computer:

| Platform | Download | Setup and status |
| --- | --- | --- |
| Windows | `SnipTory-v018-Setup.exe` | Established Windows build. Run the installer. |
| macOS — Apple Silicon (M-series) | `SnipTory-v018-macos-arm64.zip` | Test build. Extract and move SnipTory.app to Applications. [Mac setup and permissions](docs/MACOS.md). |
| macOS — Intel | `SnipTory-v018-macos-x64.zip` | Test build. [Mac setup and permissions](docs/MACOS.md). |
| Linux — x86-64 | `SnipTory-v018-linux-x64.AppImage` | First Linux build, targeting Bazzite GNOME / Wayland. [Linux setup and limitations](docs/LINUX.md). |

The filenames above are for v018; choose the corresponding files on the latest release page if a newer version is available. The `.nupkg` files are update packages, not the downloads for a first installation.

Mac builds require macOS 13 or later and are ad-hoc signed, not notarized. See the Mac guide for opening the app and granting screenshot and paste permissions. Mac update installation has a reported issue that v018 does not claim to fix. Linux does not yet support automatic paste or GIF recording.

## Quick start

1. Install the build for your platform using the links above.
2. Capture a region with **Alt+Shift+S** on Windows or **Option+Shift+S** on Mac. Linux shortcuts require desktop approval; see the Linux guide.
3. Open History with **Alt+Shift+V** on Windows or **Option+Shift+V** on Mac, then select a capture to copy it. Use your destination app's paste shortcut when automatic paste is unavailable.
4. Open the gear in History for Options, including shortcuts, the save folder, and launch at sign-in.

## Feedback

Built as a personal utility and shared for anyone who finds it useful. If you try it, [open an issue](https://github.com/Baz-Studios-LLC/SnipTory/issues) with your OS, SnipTory version, what you expected, and what happened. Feature ideas and platform-testing feedback are welcome.

## Windows installation and updates

The Windows installer creates a Start menu shortcut and can be uninstalled through Windows Settings. The blue-and-white app icon appears on the taskbar; the tray glyph is white on transparent.

Open **Options** using the gear in History or the matching tray menu. Options include launch at sign-in, automatic update checks, copy-only versus paste-back behavior, opening the capture folder, restarting the app, and checking for updates. History and Options share one always-on-top window.

Options also lets you edit all four global shortcuts. Type a combination such as `Ctrl+Shift+S`, then choose **Apply shortcuts**. Use Ctrl, Alt, or Win, optionally Shift, with a letter, number, or F1–F24. Invalid, duplicate, or unavailable combinations are rejected; previous bindings are restored on a failed change. **Restore defaults** fills the original Alt+Shift+S/V/F/G bindings; Apply saves them. Shortcuts persist across restarts and updates, and the tray menu shows the saved bindings.

Installed builds check the public GitHub release feed after launch and every six hours when automatic checks are enabled. Checking and downloading run in a background worker. When an update is available, choose **Update** to download it and restart automatically in one flow. Queued saves finish first, and Velopack replaces the app and relaunches silently without another installation wizard. Automatic checks only offer updates; they never download or restart without your click. Checks can be disabled; manual checks remain available. No GitHub login or embedded credential is needed. Uninstalled development executables explain that installation is required for updates.

Release names, tags, in-app labels, and download filenames use **v001, v002, v003**, with no decimals. `VERSION` is the source of the public release number. Cargo and installer package metadata use the numeric format required by those tools; it is not displayed as the app's release label.

Application binaries install under `%LOCALAPPDATA%\BazStudios.SnipTory\`. Capture data is separate under `%LOCALAPPDATA%\Sniptory\`, so updates and app uninstallation do not remove your history. The Windows runtime is statically linked; no .NET runtime is required to run the application. Current binaries are unsigned.

## Development

The shared library and Slint UI sources have cross-platform CI. A macOS frontend
now compiles and packages on both Mac architectures, with on-device testing still
required. The Linux frontend targets Bazzite GNOME / Wayland and packages as an AppImage. See [Linux setup and limitations](docs/LINUX.md), [the porting
guide](docs/PORTING.md) and [Mac testing guide](docs/MACOS.md).

Requires stable Rust (1.92+), the `x86_64-pc-windows-msvc` target, Visual Studio C++ Build Tools, and the Windows SDK.

```powershell
cargo run
cargo test
cargo build --release
```

The gallery opens on launch. Closing it keeps the tray utility running. Left-click the tray icon to open History; right-click for History, capture actions, Options, and Exit. The capture reticle has thin crosshair guides spanning the desktop. Preference-save feedback returns to Ready after two seconds.

| Action | Shortcut |
| --- | --- |
| Capture a region | Alt+Shift+S |
| Capture the full desktop | Alt+Shift+F |
| Record a region as GIF | Alt+Shift+G |
| Open history | Alt+Shift+V |
| Cancel selection / hide history | Escape |
| Select a gallery item | Arrow keys |
| Paste selected item | Enter |

Drag a rectangle to capture. The image is copied to the clipboard and saved as PNG. Open history and click a capture to copy it, restore the most recently focused external app, and request paste. You can focus your destination after opening History, then click a capture. Foreground tracking is event-driven and stores only window handles. Paste waits for focus restoration and released modifiers; its chosen destination is held fixed throughout that attempt. Clipboard contention is retried. If focus restoration or Windows input injection is blocked, the image stays on the clipboard for manual paste.

## Visual direction

The design standard is modern, polished, and restrained. A charcoal shell, reference navy **#162F55**, brighter blue focus accents, Segoe UI Variable typography, rounded preview cards, and thin borders create a compact utility rather than a conventional application dashboard. Lavender is excluded from the palette.

## GIF recording

Press **Alt+Shift+G**, select a region with the white reticle and red guide lines, and release to record. Screenshot guides remain blue. A red-accented bar at the bottom center of that monitor shows elapsed time, Stop, and cancel. Recording starts automatically; Stop saves to History and cancel discards it.

Recording targets 12 FPS at the selected resolution, includes the cursor, and has no audio or duration limit. A capture worker and streaming encoder exchange at most one queued frame. Slow encoding drops intermediate samples while preserving elapsed timing. Raw frames are limited to 64 MiB; memory does not grow with recording length. Recording controls are excluded using Windows display affinity. The app refuses recording if it cannot set that exclusion.

GIFs share History with screenshots, with a GIF badge and duration. Hover over a GIF to play it; move away to restore its still preview. Playback decodes frames on a background worker without retaining the whole animation. Clipboard operations provide the original animated file through Windows CF_HDROP. Destinations that accept file attachments preserve animation; the app does not publish a flattened still-image fallback. Destination-specific GIF paste/attachment support varies. Finish the recording before restarting or updating; exiting finishes saving the active recording.

Use the trash icon on a History card to delete its saved capture and thumbnail. **Clear history** is available in History and Options and removes all indexed screenshots, GIFs, and thumbnails, including older entries beyond the visible page. Both actions ask for confirmation. Settings and recordings still being encoded are preserved.

Hover over a card to reveal the view and trash buttons. The eye icon opens the original PNG or GIF in your default image viewer for viewing and zooming. Clicking the card itself retains the copy/paste behavior.

## Architecture

- `src/main.rs`: Slint gallery, callbacks, background storage worker.
- `src/native.rs`: blocking Win32 message loop, tray, hotkeys, single instance, foreground-window tracking, physical-pixel selection overlay.
- `src/capture.rs`: checked GDI capture and region cropping.
- `src/clipboard.rs`: real CF_DIB image data, clipboard retries, synthetic paste.
- `src/history.rs`: SQLite metadata, atomic PNG and thumbnail writes.
- `src/settings.rs`: persisted preferences and this app's per-user startup entry.
- `src/updates.rs`: installer-managed release checks, downloads, and restart coordination.
- `src/recording.rs`: region capture, cursor composition, bounded frame queue, and streaming GIF encoding.
- `src/preview.rs`: background GIF hover playback with bounded frame memory.
- `src/thumbnail.rs`: shared aspect-preserving sizing for screenshot thumbnails, GIF posters, and animation frames. Legacy distorted previews are regenerated from originals as History loads.
- `ui/history.slint`, `ui/options.slint`, `ui/tray.slint`: gallery, integrated Options, and matching tray menu.

For screenshots, the desktop is frozen **before** the selector is displayed. Selection crops that immutable image, so selector borders never appear in output. GIF selection uses a translucent native overlay over the live desktop so motion remains visible while dragging. Slint runs on the main thread; native integration and storage each have a blocking worker. No idle polling timer is used. A temporary 30 ms timer waits for physical modifiers to be released before paste, with a two-second timeout.

Per-monitor-v2 DPI awareness comes from the executable manifest. Selection uses virtual-desktop physical pixels, including negative monitor origins. Gallery placement is constrained to the cursor monitor's work area.

Storage lives in `%LOCALAPPDATA%\Sniptory\`: `captures/screenshots/`, `captures/gifs/`, `thumbnails/`, and `sniptory.db`. SQLite uses WAL and full synchronous writes. Missing or unreadable history assets are skipped; thumbnails can be regenerated in memory from originals. Files are written to a temporary file, flushed, then renamed before metadata is inserted.

## Scope and limitations

Phase 1 supports screenshots, a persistent gallery, tray control, global hotkeys, paste-back, saved options, and installer-managed updates. GIF recording is available with Alt+Shift+G.

GDI capture prioritizes small dependencies and simple region selection. Protected video/windows, secure desktops, exclusive fullscreen content, and HDR color fidelity are not guaranteed. Windows may return black protected content without an explicit error. A virtual desktop larger than a 512 MiB raw frame is rejected. Selection temporarily uses additional memory for its frozen and dimmed images; those buffers are freed on completion or cancellation.

Windows can prevent focus changes and synthetic input, especially into elevated applications. Successful `SendInput` delivery does not prove a target application accepted the image; arbitrary applications do not provide a universal paste acknowledgement. Hotkey conflicts are reported through tray feedback, and tray actions remain available. The tray icon is recreated after Explorer restarts.

## Validation so far

The app builds and launches on Windows. Automated checks cover reversed/clamped region cropping, PNG/GIF metadata and thumbnail persistence across database reopening, GIF frame contents/timing, and integer release labels. An earlier manual native test passed an actual desktop-pixel roundtrip through the Windows CF_DIB clipboard. The gallery was visually inspected and selection cancellation was exercised. The corrected gear and X controls were exercised in the running Windows app: Options opened, X hid the window, and the tray process remained running. Full drag-to-capture, paste-back, current UI changes, installation, and the first version-to-version update are left to the user, as requested. Mixed-DPI hardware, protected content, and elevated paste targets have not been exercised.

Next: user feedback on GIF recording, attachment compatibility, and performance.

## Release packaging

Build on Windows with the Visual Studio C++ toolchain and Windows SDK. Install .NET SDK 8 and the pinned packaging tool (build-time only):

```powershell
dotnet tool install vpk --version 1.2.161 --tool-path .tools/vpk
./scripts/Package.ps1
```

This builds the release executable, generates third-party notices, and packages the installer, portable ZIP, full update package, feed, and SHA-256 checksums under `dist/v018/`. Only the staged application files are packaged; captures and development files are excluded. Package and release filenames are normalized to the public integer release sequence, and the update feed is rewritten to match.

For the next release, advance `VERSION`, update Cargo's tool-required version metadata to match its integer value, and add the corresponding file under `release-notes/`. Commit, then run the **Package and release** GitHub Actions workflow. Publish a new release rather than replacing binaries under an existing tag.

## License and attribution

SnipTory's source is **MIT**, copyright Baz Studios LLC. Dependencies retain their own licenses. Slint is used under its Royalty-free Desktop, Mobile, and Web Applications License, with attribution on this public repository and the release download pages. The installer includes third-party notices and the Slint license.

[![Made with Slint](assets/MadeWithSlint.png)](https://slint.dev)

Choose **Options → Save location → Change…** to save new captures in a different folder. Screenshots and GIFs use separate subfolders. Existing captures stay in place and remain in History. **Use default** restores the original save location. The history database and thumbnails stay in the app data folder. A disconnected or unwritable destination reports an error instead of saving elsewhere.

Linux x86-64 (Bazzite GNOME / Wayland): download the **AppImage**, then follow [Linux setup](docs/LINUX.md). Screenshot capture and clipboard copying use the desktop portal and Wayland. GIF recording and automatic paste are not yet available on Linux.

On Windows, focus an open File Explorer folder and click a capture in History to save an original PNG or GIF copy directly into that folder. History stays open for multiple captures. Repeated clicks create numbered copies, preserving existing files. Open a regular filesystem folder; Home, search results and other virtual views cannot be used as save destinations. Other apps retain the normal copy/paste behavior.
