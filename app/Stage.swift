import AppKit
import QuartzCore
import SwiftUI
import UniformTypeIdentifiers

/// The splat being looked at, and the engine that draws it.
@Observable final class Stage {
    static let shared = Stage()
    private(set) var file: URL?
    private(set) var state = EngineState()
    private(set) var trouble = ""
    var ready: Bool { state.phase == PhaseReady.rawValue }
    var failed: Bool { state.phase == PhaseFailed.rawValue }
    @ObservationIgnored let view = SplatView()
    @ObservationIgnored fileprivate var engine: OpaquePointer?

    fileprivate func start() {
        let s = view.pixels
        engine = engine_new(Unmanaged.passUnretained(view.metal).toOpaque(), UInt32(s.width), UInt32(s.height)) { DispatchQueue.main.async { Stage.shared.refresh() } }
        engine_full_sharpness(engine!, UserDefaults.standard.bool(forKey: "sharp"))
        if let file { engine_open(engine!, file.path); Luts.shared.opened(file) }
    }
    private func refresh() {
        guard let engine else { return }
        state = engine_state(engine)
        if failed {
            var b = [CChar](repeating: 0, count: 1000)
            let n = engine_trouble(engine, &b, b.count - 1)
            trouble = String(decoding: b[..<n].map(UInt8.init(bitPattern:)), as: UTF8.self)
        }
    }
    func open(_ url: URL) {
        guard url != file else { return }
        file = url; state = EngineState()
        state.phase = PhaseOpening.rawValue
        if let engine { engine_open(engine, url.path); Luts.shared.opened(url) }
    }
    func close() { file = nil; state = EngineState(); if let engine { engine_close(engine) } }

    /// Reads the file, so not on the main thread. Returns what went wrong, if anything.
    func lut(_ u: URL?) -> String? {
        guard let engine else { return nil }
        var b = [CChar](repeating: 0, count: 500)
        let n = u.map { engine_look(engine, $0.path, &b, b.count) } ?? engine_look(engine, nil, &b, b.count)
        guard n > 0 else { return nil }
        _ = engine_look(engine, nil, &b, 0) // not the one before it either
        return String(decoding: b[..<n].map(UInt8.init(bitPattern:)), as: UTF8.self)
    }
    func lutStrength(_ v: Double) { if let engine { engine_look_strength(engine, Float(v)) } }

    func goHome() { if let engine { engine_go_home(engine) } }
    func nextUp() { if let engine { engine_next_up(engine) } }
    func keepView() { if let engine, let file { engine_keep_view(engine); Covers.shared.remake(file) } }
    func setSharp(_ on: Bool) { if let engine { engine_full_sharpness(engine, on) } }
    var light: Float { get { state.light } set { state.light = newValue; if let engine { engine_light(engine, newValue) } } }
    var lens: Float { get { state.lens } set { state.lens = newValue; if let engine { engine_lens(engine, newValue) } } }

    func savePicture() {
        guard ready, let engine, let file, let window = view.window else { return }
        let p = NSSavePanel()
        p.allowedContentTypes = [.png]
        p.nameFieldStringValue = file.deletingPathExtension().lastPathComponent
        p.directoryURL = file.deletingLastPathComponent()
        p.beginSheetModal(for: window) { answer in
            guard answer == .OK, let to = p.url else { return }
            let done = Unmanaged.passRetained(Box { image in
                let good = image.map { write($0, to, .png) } ?? false
                DispatchQueue.main.async { if !good { let a = NSAlert(); a.messageText = "The picture wasn’t saved"; a.informativeText = "Check that there’s room on the disk and that you can save to this folder."; a.beginSheetModal(for: window) } }
            }).toOpaque()
            engine_picture(engine, 3840, done) { c, rgb, w, h in Unmanaged<Box>.fromOpaque(c!).takeRetainedValue().run(picture(rgb, w, h)) }
        }
    }
}

private final class Box { let run: (CGImage?) -> Void; init(_ run: @escaping (CGImage?) -> Void) { self.run = run } }

/// Where the engine draws. Also hears the mouse, the trackpad and the keys.
final class SplatView: NSView {
    let metal = CAMetalLayer()
    var leave: () -> Void = {}
    var touched: () -> Void = {}
    private var held = Set<String>()
    private var was = NSPoint.zero
    private var engine: OpaquePointer? { Stage.shared.engine }

    override init(frame: NSRect) {
        super.init(frame: frame)
        wantsLayer = true
        metal.contentsGravity = .resizeAspectFill
        metal.isOpaque = true
        setAccessibilityElement(true); setAccessibilityRole(.image); setAccessibilityLabel("Splat")
    }
    required init?(coder: NSCoder) { fatalError() }
    override func makeBackingLayer() -> CALayer { metal }
    override var acceptsFirstResponder: Bool { true }
    override var mouseDownCanMoveWindow: Bool { false }
    var scale: CGFloat { window?.backingScaleFactor ?? 2 }
    var pixels: CGSize { CGSize(width: max(1, (bounds.width * scale).rounded()), height: max(1, (bounds.height * scale).rounded())) }

    private func fit() {
        guard window != nil, bounds.width > 1, bounds.height > 1 else { return }
        metal.contentsScale = scale
        if let engine { engine_size(engine, UInt32(pixels.width), UInt32(pixels.height)) } else { Stage.shared.start() }
    }
    override func setFrameSize(_ s: NSSize) { super.setFrameSize(s); fit() }
    override func viewDidChangeBackingProperties() { super.viewDidChangeBackingProperties(); fit() }
    override func viewDidMoveToWindow() {
        super.viewDidMoveToWindow()
        NotificationCenter.default.removeObserver(self)
        guard let window else { let_go(); return }
        fit()
        NotificationCenter.default.addObserver(self, selector: #selector(wake), name: NSWindow.didChangeOcclusionStateNotification, object: window)
        NotificationCenter.default.addObserver(self, selector: #selector(let_go), name: NSWindow.didResignKeyNotification, object: window)
        DispatchQueue.main.async { window.makeFirstResponder(self); self.wake() }
    }
    @objc private func wake() { if let engine { engine_wake(engine) } }

    // MARK: mouse and trackpad

    private func drag(_ e: NSEvent, slide: Bool) {
        guard let engine else { return }
        // Where the pointer went. At the edge of the screen it stops, but the hand goes on: then what the mouse says.
        let p = e.locationInWindow, still = p == was
        let (dx, dy) = (Float((still ? e.deltaX : p.x - was.x) * scale), Float((still ? e.deltaY : was.y - p.y) * scale))
        was = p
        if slide { engine_slide(engine, dx, dy) } else { engine_orbit(engine, dx, dy) }
        touched()
    }
    override func rightMouseDown(with e: NSEvent) { was = e.locationInWindow }
    override func otherMouseDown(with e: NSEvent) { was = e.locationInWindow }
    override func mouseDown(with e: NSEvent) { was = e.locationInWindow; window?.makeFirstResponder(self); if e.clickCount == 2 { focus(e) } }
    override func mouseDragged(with e: NSEvent) { drag(e, slide: e.modifierFlags.contains(.shift)) }
    override func rightMouseDragged(with e: NSEvent) { drag(e, slide: true) }
    override func otherMouseDragged(with e: NSEvent) { drag(e, slide: true) }
    override func scrollWheel(with e: NSEvent) {
        guard let engine, e.scrollingDeltaY != 0 else { return }
        engine_zoom(engine, Float(-e.scrollingDeltaY * (e.hasPreciseScrollingDeltas ? 0.0044 : 0.12)))
        touched()
    }
    override func magnify(with e: NSEvent) { if let engine { engine_zoom(engine, Float(-log(max(0.2, 1 + e.magnification)))); touched() } }
    override func smartMagnify(with e: NSEvent) { focus(e) }
    private func focus(_ e: NSEvent) {
        let p = convert(e.locationInWindow, from: nil)
        if let engine { engine_focus(engine, Float(p.x * scale), Float((bounds.height - p.y) * scale)) }
    }

    // MARK: keys

    override func keyDown(with e: NSEvent) {
        let s = Stage.shared, k = e.charactersIgnoringModifiers?.lowercased() ?? ""
        if e.modifierFlags.contains(.command) { return super.keyDown(with: e) }
        switch k {
        case "w", "a", "s", "d", "q", "e": if held.insert(k).inserted { walk() }; touched()
        case "r": s.goHome()
        case "b": s.light = [1, 1.35, 1.7, 2.1].first { $0 > s.light + 0.01 } ?? 1
        case "]": s.lens = min(200, s.lens * 1.12)
        case "[": s.lens = max(14, s.lens / 1.12)
        case "u": s.nextUp()
        case "l": Luts.shared.next()
        case "\u{1b}": if window?.styleMask.contains(.fullScreen) == true { window?.toggleFullScreen(nil) } else { leave() }
        default: super.keyDown(with: e)
        }
    }
    override func keyUp(with e: NSEvent) { if held.remove(e.charactersIgnoringModifiers?.lowercased() ?? "") != nil { walk() } }
    @objc private func let_go() { if !held.isEmpty { held = []; walk() } }
    private func walk() {
        let on = { (k: String) -> Float in self.held.contains(k) ? 1 : 0 }
        if let engine { engine_walk(engine, on("d") - on("a"), on("e") - on("q"), on("w") - on("s")) }
    }
}

struct SplatPicture: NSViewRepresentable {
    func makeNSView(context: Context) -> SplatView { Stage.shared.view }
    func updateNSView(_ v: SplatView, context: Context) {}
}
