# SnipTory for macOS

The v018 development port keeps SnipTory's existing screenshot → History → paste
workflow and adds native GIF recording. Windows retains its native capture and
clipboard backend. This branch is under active validation; the published v017
Mac release does not include the v018 recording work.

## Build and install

Requires macOS 13+, Xcode command-line tools, stable Rust 1.92+, and the .NET 8 SDK
for packaging only. No .NET runtime is needed to run SnipTory.

```sh
cargo test --locked
cargo build --release --locked
dotnet tool install vpk --version 1.2.161 --tool-path .tools/vpk
bash scripts/Package-Mac.sh --skip-build
```

Cargo also compiles `native/macos/CaptureHelper.swift` with Apple's Swift compiler
and places `sniptory-capture` next to the Rust executable. Both must be present.
Packaging includes the native helper, updater, icon, and third-party notices.
The ZIP and update package appear in `dist/v018-macos-arm64/` on Apple Silicon
or `dist/v018-macos-x64/` on Intel. Unzip and move **SnipTory.app** to a writable
Applications folder (for example `~/Applications`), then open it.

The default build is ad-hoc signed. Set `SNIPTORY_SIGN_IDENTITY` to an existing
Developer ID identity to use it for signing. Developer ID signing alone is not
notarization. If macOS blocks this local build, try opening it first, then use
its app-specific **Open Anyway** option in Privacy & Security. Do not change
Gatekeeper globally. Ad-hoc signatures may require renewed permissions after
rebuilding the app.

## Capture and History

- **Option+Shift+S**: drag a screenshot region; Escape cancels. The desktop is
  captured before the selector appears, so selection guides never enter output.
- **Option+Shift+F**: capture the full desktop. Displays are composited at the
  highest connected backing scale, preserving their relative layout. A canvas
  larger than 512 MiB is rejected rather than exhausting memory.
- **Option+Shift+G**: select a GIF region. Stop saves; Cancel discards. Repeating
  the shortcut stops the active recording. A region can be selected on any
  connected display; each selection stays within its starting display.
- **Option+Shift+V**: open History. Clicking a card copies it, and optionally
  restores the last external app and requests ⌘V. Eye opens the original file;
  trash and Clear history ask for confirmation.

ScreenCaptureKit captures at native backing resolution. GIF capture requests
12 FPS, includes the cursor, and excludes SnipTory's recording controls and
History window. No audio is recorded. The encoder is shared with Windows:
one waiting raw frame, streaming output, elapsed-time preservation when frames
are dropped, and a 64 MiB limit per raw frame. ScreenCaptureKit has a separate
three-frame queue. A static display can produce fewer frames without shortening
the animation. There is no recording duration limit.

PNG clipboard contents use native image data. GIFs use a native file URL;
destination applications must support animated file attachments. SnipTory does
not flatten GIFs to a still image. Hover playback remains a bounded background
operation using the shared preview code.

## Permissions and storage

Allow **SnipTory** in System Settings → Privacy & Security → Screen Recording
(the label may mention System Audio). Restart if macOS requests it. Automatic
paste additionally needs **Accessibility** permission for SnipTory. Without it,
the capture stays on the clipboard for manual ⌘V. A sent paste keystroke does not
prove the destination accepted an attachment.

History and preferences live in `~/Library/Application Support/SnipTory`, outside
the app bundle. Changing the save location affects new captures only. Unavailable
locations report an error instead of silently redirecting captures. Launch at
login uses the app's per-user LaunchAgent and is opt-in from Options.

Updates use the existing architecture-specific Velopack feeds. Checks and downloads
run off the UI thread; installation requires the user's Update action. Pending
capture saves finish before exit. Restart/update is blocked during selection;
quitting or restarting during GIF recording first stops and saves it.

## Validation and development

Use a separate library for destructive UI tests:

```sh
open -n /absolute/path/SnipTory.app --args --data-dir /absolute/path/test-data
```

The data override is preserved on ordinary restart. Do not test startup registration
or in-app updates against the production library unintentionally. The updater's
bundle replacement can be tested against an isolated installed copy without launch.

Automated native recording test (requires a real desktop and Screen Recording
permission; briefly displays recording controls and captures a small region):

```sh
cargo test --locked --bin sniptory native_recording_survives_history_reopen -- --ignored --nocapture
```

See [Mac validation status](MACOS-VALIDATION.md) for evidence and outstanding checks.

## Release maintenance

Build Windows and both Mac architectures before publishing. The existing release
workflow publishes all platform assets/feeds together. Never replace a published
version's artifacts or publish a latest release containing only Windows assets;
Mac clients use the latest release feed directory too.
