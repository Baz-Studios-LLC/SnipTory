// ScreenCaptureKit/AppKit boundary. This bundled helper sends a bounded stream
// of RGBA frames to Rust; history, GIF encoding and preferences stay shared.
import AppKit
@preconcurrency import ScreenCaptureKit
import CoreMedia
import CoreVideo
import CoreImage

func fail(_ message: String) -> Never {
    FileHandle.standardError.write(Data((message + "\n").utf8))
    exit(1)
}
func write<T: FixedWidthInteger>(_ value: T) {
    var little = value.littleEndian
    withUnsafeBytes(of: &little) { FileHandle.standardOutput.write(Data($0)) }
}
func displayID(_ screen: NSScreen) -> CGDirectDisplayID {
    (screen.deviceDescription[NSDeviceDescriptionKey("NSScreenNumber")] as! NSNumber).uint32Value
}

final class SelectionWindow: NSWindow {
    override var canBecomeKey: Bool { true }
}
final class SelectionView: NSView {
    let selected: (NSScreen, CGRect) -> Void
    let cancelled: () -> Void
    let screen: NSScreen
    var frozen: NSImage?
    var origin: NSPoint?
    var point = NSPoint.zero
    init(screen: NSScreen, selected: @escaping (NSScreen, CGRect) -> Void, cancelled: @escaping () -> Void) {
        self.screen = screen; self.selected = selected; self.cancelled = cancelled
        super.init(frame: NSRect(origin: .zero, size: screen.frame.size))
        addTrackingArea(NSTrackingArea(rect: bounds, options: [.mouseMoved, .activeAlways, .inVisibleRect], owner: self))
    }
    required init?(coder: NSCoder) { fatalError() }
    override var acceptsFirstResponder: Bool { true }
    override func resetCursorRects() { addCursorRect(bounds, cursor: .crosshair) }
    var selection: CGRect {
        guard let a = origin else { return .zero }
        return CGRect(x: min(a.x, point.x), y: min(a.y, point.y), width: abs(a.x-point.x), height: abs(a.y-point.y)).intersection(bounds)
    }
    override func draw(_ dirtyRect: NSRect) {
        frozen?.draw(in: bounds)
        NSColor.black.withAlphaComponent(0.20).setFill(); bounds.fill()
        let lines = NSBezierPath()
        lines.move(to: NSPoint(x: point.x, y: 0)); lines.line(to: NSPoint(x: point.x, y: bounds.height))
        lines.move(to: NSPoint(x: 0, y: point.y)); lines.line(to: NSPoint(x: bounds.width, y: point.y))
        (frozen == nil ? NSColor.systemRed : NSColor.systemBlue).setStroke(); lines.lineWidth = 1; lines.stroke()
        if origin != nil {
            NSColor.white.setStroke(); let border = NSBezierPath(rect: selection); border.lineWidth = 2; border.stroke()
        }
        let text = frozen == nil ? "Drag to record a GIF · Esc to cancel" : "Drag to capture · Esc to cancel"
        text.draw(at: NSPoint(x: 24, y: bounds.height - 44), withAttributes: [.font: NSFont.systemFont(ofSize: 15, weight: .medium), .foregroundColor: NSColor.white])
    }
    override func mouseMoved(with event: NSEvent) { point = convert(event.locationInWindow, from: nil); needsDisplay = true }
    override func mouseDown(with event: NSEvent) { mouseMoved(with: event); origin = point }
    override func mouseDragged(with event: NSEvent) { mouseMoved(with: event) }
    override func mouseUp(with event: NSEvent) {
        mouseMoved(with: event)
        if selection.width >= 2 && selection.height >= 2 { selected(screen, selection) }
        else { origin = nil; needsDisplay = true }
    }
    override func keyDown(with event: NSEvent) { if event.keyCode == 53 { cancelled() } }
}

// UI is main-thread confined. Frame state belongs to queue; dimensions/start
// time are set before startCapture and remain immutable until process exit.
final class Recorder: NSObject, NSApplicationDelegate, SCStreamOutput, SCStreamDelegate, @unchecked Sendable {
    var overlays: [NSWindow] = []
    var stream: SCStream?
    var bar: NSPanel?
    var timer: Timer?
    var clock: NSTextField?
    let queue = DispatchQueue(label: "com.bazstudios.sniptory.frames")
    var started = DispatchTime.now()
    var finishing = false // main-thread only
    var sentFrame = false // frame queue only
    var width = 0
    var height = 0
    var parentPID: pid_t = 0
    var selectionCommitted = false
    var testRegion: CGRect?
    var testDuration: TimeInterval = 2

    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.accessory)
        if let value = ProcessInfo.processInfo.environment["SNIPTORY_PARENT_PID"] { parentPID = pid_t(value) ?? 0 }
        // Parent EOF also cancels selection/capture, so a crashed app leaves no recorder behind.
        DispatchQueue.global().async {
            while let line = readLine() {
                DispatchQueue.main.async { self.finish(cancel: line != "stop") }
            }
            DispatchQueue.main.async { self.finish(cancel: true) }
        }
        Task { @MainActor in
            do {
                // Request access before presenting the selector. Errors remain visible in History.
                _ = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
                if !finishing {
                    if let rect = testRegion, let screen = NSScreen.screens.first { begin(screen: screen, rect: rect.intersection(NSRect(origin: .zero, size: screen.frame.size))) }
                    else { showSelection() }
                }
            } catch { fail("Screen capture unavailable. Allow SnipTory in System Settings → Privacy & Security → Screen Recording. \(error.localizedDescription)") }
        }
    }
    func showSelection() {
        for screen in NSScreen.screens {
            let window = SelectionWindow(contentRect: screen.frame, styleMask: .borderless, backing: .buffered, defer: false)
            window.isReleasedWhenClosed = false
            window.level = .screenSaver
            window.backgroundColor = .clear; window.isOpaque = false; window.hasShadow = false
            window.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
            let view = SelectionView(screen: screen, selected: { [weak self] screen, rect in
                self?.begin(screen: screen, rect: rect)
            }, cancelled: { [weak self] in self?.finish(cancel: true) })
            window.contentView = view; window.acceptsMouseMovedEvents = true
            window.makeKeyAndOrderFront(nil); window.makeFirstResponder(view)
            overlays.append(window)
        }
        NSApp.activate(ignoringOtherApps: true)
    }
    func begin(screen: NSScreen, rect: CGRect) {
        guard !selectionCommitted else { return }; selectionCommitted = true
        overlays.forEach { $0.orderOut(nil) }; overlays.removeAll()
        // Register the controls with WindowServer before constructing the
        // exclusion filter; hidden selector windows may disappear from content.
        showBar(screen: screen)
        Task { @MainActor in
            do {
                let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
                guard !finishing else { return }
                guard let display = content.displays.first(where: { $0.displayID == displayID(screen) }) else {
                    fail("The selected display was disconnected. Please select again.")
                }
                // SCK sourceRect uses logical display points with a top-left origin.
                let source = CGRect(x: rect.minX, y: screen.frame.height - rect.maxY, width: rect.width, height: rect.height)
                let scale = screen.backingScaleFactor
                width = Int((source.width * scale).rounded()); height = Int((source.height * scale).rounded())
                guard width > 0 && height > 0 && width <= 65535 && height <= 65535 && width * height * 4 <= 64 * 1024 * 1024 else {
                    fail("Choose a smaller GIF region (maximum 64 MiB per raw frame).")
                }
                // Excluding the recorder application keeps the control bar out of every frame,
                // including when the user moves it over the selected area.
                let excluded = content.applications.filter { $0.processID == getpid() || $0.processID == parentPID }
                guard excluded.contains(where: { $0.processID == getpid() }) else { fail("Cannot exclude recording controls from the capture.") }
                let filter = SCContentFilter(display: display, excludingApplications: excluded, exceptingWindows: [])
                let config = SCStreamConfiguration()
                config.width = width; config.height = height; config.sourceRect = source
                config.pixelFormat = kCVPixelFormatType_32BGRA
                config.minimumFrameInterval = CMTime(value: 1, timescale: 12)
                config.queueDepth = 3; config.showsCursor = true; config.capturesAudio = false
                config.colorSpaceName = CGColorSpace.sRGB
                let recording = SCStream(filter: filter, configuration: config, delegate: self)
                try recording.addStreamOutput(self, type: .screen, sampleHandlerQueue: queue)
                FileHandle.standardOutput.write(Data("SNIP".utf8)); write(UInt32(width)); write(UInt32(height))
                stream = recording; started = .now()
                try await recording.startCapture()
                if !finishing {
                    if testRegion != nil { DispatchQueue.main.asyncAfter(deadline: .now() + testDuration) { self.finish(cancel: false) } }
                }
            } catch { fail("Could not start GIF recording: \(error.localizedDescription)") }
        }
    }
    func showBar(screen: NSScreen) {
        let frame = screen.visibleFrame
        let panel = NSPanel(contentRect: NSRect(x: frame.midX-164, y: frame.minY+24, width: 328, height: 58), styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: false)
        panel.isReleasedWhenClosed = false; panel.level = .floating
        panel.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
        panel.backgroundColor = NSColor(calibratedRed: 0.075, green: 0.09, blue: 0.12, alpha: 1)
        panel.isMovableByWindowBackground = true; panel.hasShadow = true
        let label = NSTextField(labelWithString: "● Recording GIF   0:00")
        label.textColor = .systemRed; label.font = .systemFont(ofSize: 13, weight: .semibold)
        label.frame = NSRect(x: 14, y: 19, width: 180, height: 20)
        panel.contentView?.addSubview(label); clock = label
        let stop = NSButton(title: "Stop", target: self, action: #selector(stopClicked))
        stop.bezelStyle = .rounded; stop.frame = NSRect(x: 195, y: 13, width: 65, height: 32)
        let cancel = NSButton(title: "Cancel", target: self, action: #selector(cancelClicked))
        cancel.bezelStyle = .rounded; cancel.frame = NSRect(x: 257, y: 13, width: 65, height: 32)
        panel.contentView?.addSubview(stop); panel.contentView?.addSubview(cancel)
        panel.orderFrontRegardless(); bar = panel
        timer = Timer.scheduledTimer(withTimeInterval: 0.25, repeats: true) { [weak self] _ in
            guard let self = self else { return }
            let seconds = Int(self.elapsedMilliseconds() / 1000)
            self.clock?.stringValue = String(format: "● Recording GIF   %d:%02d", seconds / 60, seconds % 60)
        }
    }
    func elapsedMilliseconds() -> UInt64 { (DispatchTime.now().uptimeNanoseconds - started.uptimeNanoseconds) / 1_000_000 }
    @objc func stopClicked() { finish(cancel: false) }
    @objc func cancelClicked() { finish(cancel: true) }
    func finish(cancel: Bool) {
        guard !finishing else { return }; finishing = true
        overlays.forEach { $0.orderOut(nil) }; overlays.removeAll()
        timer?.invalidate(); bar?.orderOut(nil)
        Task { @MainActor in
            if let recording = stream {
                do { try await recording.stopCapture() }
                catch { if !cancel { fail("Could not finish GIF recording: \(error.localizedDescription)") } }
                // Drain in-flight callbacks before sending the terminal record.
                queue.async {
                    write(UInt8(cancel ? 3 : 2)); write(self.elapsedMilliseconds())
                    exit(0)
                }
            } else { exit(0) }
        }
    }
    func stream(_ stream: SCStream, didStopWithError error: Error) {
        fail("Recording interrupted: \(error.localizedDescription)")
    }
    func stream(_ stream: SCStream, didOutputSampleBuffer sampleBuffer: CMSampleBuffer, of type: SCStreamOutputType) {
        guard type == .screen, sampleBuffer.isValid,
              let attachments = CMSampleBufferGetSampleAttachmentsArray(sampleBuffer, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]],
              let status = attachments.first?[.status] as? Int, status == SCFrameStatus.complete.rawValue,
              let buffer = sampleBuffer.imageBuffer else { return }
        let at = sentFrame ? elapsedMilliseconds() : 0
        sentFrame = true
        guard CVPixelBufferGetWidth(buffer) == width && CVPixelBufferGetHeight(buffer) == height else { fail("The capture dimensions changed. Start a new recording.") }
        CVPixelBufferLockBaseAddress(buffer, .readOnly)
        defer { CVPixelBufferUnlockBaseAddress(buffer, .readOnly) }
        guard let base = CVPixelBufferGetBaseAddress(buffer) else { return }
        let stride = CVPixelBufferGetBytesPerRow(buffer)
        var rgba = Data(count: width * height * 4)
        rgba.withUnsafeMutableBytes { bytes in
            let output = bytes.baseAddress!.assumingMemoryBound(to: UInt8.self)
            let input = base.assumingMemoryBound(to: UInt8.self)
            for y in 0..<height {
                for x in 0..<width {
                    let src = y * stride + x * 4, dst = (y * width + x) * 4
                    output[dst] = input[src+2]; output[dst+1] = input[src+1]; output[dst+2] = input[src]; output[dst+3] = 255
                }
            }
        }
        // Blocking pipe plus SCK's three-frame queue bounds memory independently of duration.
        write(UInt8(1)); write(at); FileHandle.standardOutput.write(rgba)
    }
}

// One-shot stream works on macOS 13 as well as newer systems. The snapshot is
// captured BEFORE selection windows appear, so guides never enter the image.
// Mutable continuation is confined to queue; the context is only used there.
final class Snapshot: NSObject, SCStreamOutput, SCStreamDelegate, @unchecked Sendable {
    let queue = DispatchQueue(label: "com.bazstudios.sniptory.snapshot")
    var continuation: CheckedContinuation<CGImage, Error>?
    let context = CIContext(options: [.cacheIntermediates: false])
    func complete(_ result: Result<CGImage, Error>) {
        guard let pending = continuation else { return }; continuation = nil
        pending.resume(with: result)
    }
    func stream(_ stream: SCStream, didStopWithError error: Error) { queue.async { self.complete(.failure(error)) } }
    func stream(_ stream: SCStream, didOutputSampleBuffer sample: CMSampleBuffer, of type: SCStreamOutputType) {
        guard continuation != nil, type == .screen, sample.isValid,
              let attachments = CMSampleBufferGetSampleAttachmentsArray(sample, createIfNecessary: false) as? [[SCStreamFrameInfo: Any]],
              let status = attachments.first?[.status] as? Int, status == SCFrameStatus.complete.rawValue,
              let buffer = sample.imageBuffer else { return }
        let image = CIImage(cvPixelBuffer: buffer)
        if let cg = context.createCGImage(image, from: image.extent) { complete(.success(cg)) }
    }
    func capture(display: SCDisplay, scale: CGFloat) async throws -> CGImage {
        let config = SCStreamConfiguration()
        config.width = Int(CGFloat(display.width) * scale); config.height = Int(CGFloat(display.height) * scale)
        config.pixelFormat = kCVPixelFormatType_32BGRA; config.queueDepth = 3
        config.showsCursor = false; config.colorSpaceName = CGColorSpace.sRGB
        let filter = SCContentFilter(display: display, excludingWindows: [])
        let stream = SCStream(filter: filter, configuration: config, delegate: self)
        try stream.addStreamOutput(self, type: .screen, sampleHandlerQueue: queue)
        let image: CGImage
        do {
            image = try await withCheckedThrowingContinuation { pending in
                queue.async {
                    self.continuation = pending
                    stream.startCapture { error in
                        if let error = error { self.queue.async { self.complete(.failure(error)) } }
                    }
                    self.queue.asyncAfter(deadline: .now() + 10) {
                        self.complete(.failure(NSError(domain: "SnipTory", code: 1, userInfo: [NSLocalizedDescriptionKey: "The display did not deliver a screenshot. Check Screen Recording permission."])))
                    }
                }
            }
        } catch { try? await stream.stopCapture(); throw error }
        try await stream.stopCapture()
        return image
    }
}
final class Screenshot: NSObject, NSApplicationDelegate {
    var windows: [NSWindow] = []
    var images: [CGDirectDisplayID: CGImage] = [:]
    let full: Bool
    let destination: URL
    init(full: Bool, path: String) { self.full = full; destination = URL(fileURLWithPath: path) }
    func applicationDidFinishLaunching(_ notification: Notification) {
        NSApp.setActivationPolicy(.accessory)
        Task { @MainActor in
            do {
                let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
                let screens = NSScreen.screens
                let union = screens.reduce(CGRect.null) { $0.union($1.frame) }
                let scale = screens.map { $0.backingScaleFactor }.max() ?? 1
                guard union.width * union.height * scale * scale * 4 <= 512 * 1024 * 1024 else { fail("Desktop capture exceeds the 512 MiB image limit.") }
                for screen in screens {
                    guard let display = content.displays.first(where: { $0.displayID == displayID(screen) }) else { fail("A display was disconnected. Try capturing again.") }
                    images[display.displayID] = try await Snapshot().capture(display: display, scale: screen.backingScaleFactor)
                }
                if full {
                    guard let context = CGContext(data: nil, width: Int(union.width * scale), height: Int(union.height * scale), bitsPerComponent: 8, bytesPerRow: 0, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: CGImageAlphaInfo.premultipliedLast.rawValue) else { fail("Could not allocate screenshot.") }
                    for screen in screens {
                        let frame = screen.frame
                        context.draw(images[displayID(screen)]!, in: CGRect(x: (frame.minX - union.minX) * scale, y: (frame.minY - union.minY) * scale, width: frame.width * scale, height: frame.height * scale))
                    }
                    save(context.makeImage()!)
                } else { select(screens: screens) }
            } catch { fail("Screenshot unavailable. Allow SnipTory in System Settings → Privacy & Security → Screen Recording. \(error.localizedDescription)") }
        }
    }
    func select(screens: [NSScreen]) {
        for screen in screens {
            let window = SelectionWindow(contentRect: screen.frame, styleMask: .borderless, backing: .buffered, defer: false)
            window.isReleasedWhenClosed = false; window.level = .screenSaver
            window.isOpaque = true; window.hasShadow = false
            window.collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary]
            let view = SelectionView(screen: screen, selected: { [weak self] screen, rect in
                guard let self = self, let image = self.images[displayID(screen)] else { return }
                let sx = CGFloat(image.width) / screen.frame.width, sy = CGFloat(image.height) / screen.frame.height
                let pixels = CGRect(x: rect.minX * sx, y: (screen.frame.height - rect.maxY) * sy, width: rect.width * sx, height: rect.height * sy).integral
                guard let cropped = image.cropping(to: pixels) else { fail("Invalid screenshot selection.") }
                self.save(cropped)
            }, cancelled: { exit(0) })
            view.frozen = NSImage(cgImage: images[displayID(screen)]!, size: screen.frame.size)
            window.contentView = view; window.acceptsMouseMovedEvents = true
            window.makeKeyAndOrderFront(nil); window.makeFirstResponder(view); windows.append(window)
        }
        NSApp.activate(ignoringOtherApps: true)
    }
    func save(_ image: CGImage) {
        do {
            guard let png = NSBitmapImageRep(cgImage: image).representation(using: .png, properties: [:]) else { fail("Could not encode screenshot.") }
            try png.write(to: destination, options: .atomic)
            exit(0)
        } catch { fail("Could not save screenshot: \(error.localizedDescription)") }
    }
}

let args = CommandLine.arguments
if args.count == 3 && args[1] == "clipboard-file" {
    let url = URL(fileURLWithPath: args[2])
    guard FileManager.default.fileExists(atPath: url.path) else { fail("The capture file is missing.") }
    NSPasteboard.general.clearContents()
    guard NSPasteboard.general.writeObjects([url as NSURL]) else { fail("Could not copy the capture file.") }
    exit(0)
}
if args.count == 2 && args[1] == "permission-check" {
    print(CGPreflightScreenCaptureAccess() ? "granted" : "not-granted")
    exit(0)
}
if args.count == 3 && ["screenshot-region", "screenshot-full"].contains(args[1]) {
    let app = NSApplication.shared
    let screenshot = Screenshot(full: args[1] == "screenshot-full", path: args[2])
    app.delegate = screenshot
    app.run()
    exit(0)
}
let testRecording = args.count == 7 && args[1] == "record-test"
guard (args.count == 2 && args[1] == "record") || testRecording else { fail("Unknown capture operation") }
let app = NSApplication.shared
let recorder = Recorder()
if testRecording {
    let numbers = args.dropFirst(2).compactMap(Double.init)
    guard numbers.count == 5, numbers.allSatisfy({ $0.isFinite }), numbers[2] > 0, numbers[3] > 0, numbers[4] > 0, numbers[4] <= 30 else { fail("Invalid recording test region or duration") }
    recorder.testRegion = CGRect(x: numbers[0], y: numbers[1], width: numbers[2], height: numbers[3])
    recorder.testDuration = numbers[4]
}
app.delegate = recorder
app.run()
