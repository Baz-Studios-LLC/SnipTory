# Mac port validation — work in progress

This is an evidence log, not a claim that the port is ready to replace the user's
current capture app. Local source is ahead of the first v018 test ZIP. Repackage
and retest the final revision before delivery.

## Evidence collected (2026-11-30)

- Apple Silicon host, macOS 27.2.1, Swift 6.4.2; deployment target macOS 13.
- 16 automated tests pass: shared persistence/deletion/preferences/thumbnail
  checks, GIF contents and timing, cancellation/failure cleanup, frame bounds,
  native frame protocol validation, integer release labels.
- Optimized Rust frontend and native Swift helper compile successfully.
- An 11 MiB v018 ZIP and full update package were generated with Velopack 1.2.161.
  Extracted ZIP passes `codesign --verify --deep --strict`.
- History startup bug fixed by deferring initial presentation until AppKit finishes
  launch. Rebuilt app observed onscreen and empty-History layout visually inspected.
- Bundled app launched with isolated `--data-dir`; observed alive in its native
  event loop, about 43.5 MiB physical footprint in an idle process sample.
- ScreenCaptureKit backend saved an actual 3840×2160 full-desktop PNG.
- Native timed recording captured a 320×180-point region at 640×360 pixels,
  delivered 3 frames from a static region, and stopped at 2159 ms.
- Opt-in native integration test passed: actual 640×360 GIF, 2168 ms, decoded
  timing within tolerance, thumbnail generated, metadata retained after History reopen.
- Published v017 ZIP checksum verified. Its real UpdateMac helper applied the
  local v018 package to an isolated app copy; Info.plist advanced to 018 and
  strict deep signature verification passed afterward. No user library changed.
- Clippy completes with style warnings, including pre-existing nested-if and
  platform-return warnings. Strict `-D warnings` is not a clean baseline.
- No Developer ID signing identity is installed. Current packages are ad-hoc
  signed and not notarized.

## Still required

- Verify History across Space switches/full-screen apps and in the final package.
- Exercise actual region drags, Escape/cancel, controls and hotkeys, image and GIF
  clipboard attachment, automatic paste-back, previews, settings, folder changes,
  restart, login launch, and permission refusal/recovery.
- Verify recording controls never enter captured frames; motion and long-recording
  memory behavior; pending-save failures during quit.
- Check Retina/mixed-DPI multiple displays and display disconnect behavior. Only
  one physical display has been observed so far.
- Windows build/tests and Intel Mac build; do not claim Windows or Intel on-device
  testing from an Apple Silicon run.
- Refresh docs/release notes, package the final revision, verify checksums and
  install instructions, and provide final artifact links.

## Tool limitations observed

The native UI inspection service failed twice with an expired continuation error.
System Events automation was denied Accessibility access. Native screen capture
was permitted. App lifecycle, screen capture, and updater checks can proceed
without this automation, but click/keyboard/paste interaction checks remain unproven.
