import AppKit
import CryptoKit
import ImageIO
import UniformTypeIdentifiers

func picture(_ rgb: UnsafePointer<UInt8>, _ w: UInt32, _ h: UInt32, tall: UInt32 = 1) -> CGImage? {
    let d = Data(bytes: rgb, count: Int(w * h * tall) * 3)
    return CGDataProvider(data: d as CFData).flatMap { CGImage(width: Int(w), height: Int(h * tall), bitsPerComponent: 8, bitsPerPixel: 24, bytesPerRow: Int(w) * 3, space: CGColorSpace(name: CGColorSpace.sRGB)!, bitmapInfo: [], provider: $0, decode: nil, shouldInterpolate: true, intent: .defaultIntent) }
}
@discardableResult func write(_ i: CGImage, _ to: URL, _ kind: UTType, quality: Double = 0.8) -> Bool {
    guard let d = CGImageDestinationCreateWithURL(to as CFURL, kind.identifier as CFString, 1, nil) else { return false }
    CGImageDestinationAddImage(d, i, [kCGImageDestinationLossyCompressionQuality: quality] as CFDictionary)
    return CGImageDestinationFinalize(d)
}

/// How many pictures make one turn of a cover, and the size of the cover. The turning ones are half as wide.
let turns = 48, coverSize = (w: 1200, h: 750)

private final class Reel { var frames = Data(); var first = true; let at: String; init(_ at: String) { self.at = at } }

/// In a copy of the app without a window. Writes AT.jpg, says so, then AT.turn.jpg (all the pictures of one turn, one above the other).
func makeCover(of file: String, at: String) -> Never {
    let reel = Reel(at)
    let n = engine_cover(file, UInt32(coverSize.w), UInt32(coverSize.h), UInt32(turns), Unmanaged.passUnretained(reel).toOpaque()) { c, rgb, w, h in
        let r = Unmanaged<Reel>.fromOpaque(c!).takeUnretainedValue()
        if r.first { r.first = false; if let i = picture(rgb, w, h) { write(i, URL(filePath: r.at + ".jpg"), .jpeg, quality: 0.85) }; print("cover"); fflush(stdout) } else { r.frames.append(rgb, count: Int(w * h) * 3) }
    }
    guard n > 0 else { exit(1) }
    let strip = reel.frames.withUnsafeBytes { picture($0.bindMemory(to: UInt8.self).baseAddress!, UInt32(coverSize.w / 2), UInt32(coverSize.h / 2), tall: UInt32(turns)) }
    if let strip { write(strip, URL(filePath: at + ".turn.jpg"), .jpeg, quality: 0.72) }
    try? "\(n)".write(toFile: at + ".txt", atomically: true, encoding: .utf8)
    exit(0)
}
func makePicture(of file: String, at: String, _ w: UInt32, _ h: UInt32) -> Never {
    let reel = Reel(at)
    let n = engine_cover(file, w, h, 0, Unmanaged.passUnretained(reel).toOpaque()) { c, rgb, w, h in
        if let i = picture(rgb, w, h) { write(i, URL(filePath: Unmanaged<Reel>.fromOpaque(c!).takeUnretainedValue().at), .png) }
    }
    print(n, "splats"); exit(n > 0 ? 0 : 1)
}

/// The pictures in the library. They are made once per file, one file at a time, and kept.
@Observable final class Covers {
    static let shared = Covers()
    struct Cover { var picture: NSImage?; var splats: Int?; var failed = false }
    private(set) var all: [URL: Cover] = [:]
    @ObservationIgnored private var queue: [URL] = []
    @ObservationIgnored private var busy = false

    /// With the splats when they are on an external disk, to spare the Mac's own.
    @ObservationIgnored private let place: URL = {
        let fm = FileManager.default
        let out = Library.shared.folders.first { $0.path.hasPrefix("/Volumes/") && fm.isWritableFile(atPath: $0.path) }
        let p = out?.appending(path: ".covers") ?? URL.cachesDirectory.appending(path: "Splat Viewer")
        try? fm.createDirectory(at: p, withIntermediateDirectories: true)
        return p
    }()
    private func stem(_ f: URL) -> String {
        let v = try? FileManager.default.attributesOfItem(atPath: f.path)
        let s = "\(f.path)|\(v?[.size] ?? 0)|\((v?[.modificationDate] as? Date)?.timeIntervalSince1970 ?? 0)"
        return place.appending(path: SHA256.hash(data: Data(s.utf8)).prefix(10).map { String(format: "%02x", $0) }.joined()).path
    }
    func want(_ f: URL) {
        guard all[f] == nil else { return }
        let s = stem(f)
        if let i = NSImage(contentsOfFile: s + ".jpg"), let n = try? String(contentsOfFile: s + ".txt", encoding: .utf8) { all[f] = Cover(picture: i, splats: Int(n)); return }
        all[f] = Cover(); queue.append(f); next()
    }
    /// After the opening view was changed. The old picture stays until the new one is there.
    func remake(_ f: URL) {
        try? FileManager.default.removeItem(atPath: stem(f) + ".txt")
        if !queue.contains(f) { queue.append(f) }
        next()
    }
    /// The file itself is a different one now.
    func changed(_ f: URL) { if all[f] != nil { all[f] = nil; want(f) } }
    func renamed(_ from: URL, _ to: URL) {
        let new = stem(to)
        // the name of the kept pictures follows from the file's path
        let v = try? FileManager.default.attributesOfItem(atPath: to.path)
        let s = "\(from.path)|\(v?[.size] ?? 0)|\((v?[.modificationDate] as? Date)?.timeIntervalSince1970 ?? 0)"
        let old = place.appending(path: SHA256.hash(data: Data(s.utf8)).prefix(10).map { String(format: "%02x", $0) }.joined()).path
        for e in [".jpg", ".turn.jpg", ".txt"] { try? FileManager.default.moveItem(atPath: old + e, toPath: new + e) }
        all[to] = all.removeValue(forKey: from)
    }
    /// One turn, as separate pictures.
    func turn(_ f: URL) async -> [CGImage] {
        let s = stem(f)
        return await Task.detached(priority: .userInitiated) {
            guard let d = CGImageSourceCreateWithURL(URL(filePath: s + ".turn.jpg") as CFURL, nil), let i = CGImageSourceCreateImageAtIndex(d, 0, [kCGImageSourceShouldCacheImmediately: true] as CFDictionary) else { return [] }
            let h = i.height / turns
            return (0..<turns).compactMap { i.cropping(to: CGRect(x: 0, y: $0 * h, width: i.width, height: h)) }
        }.value
    }
    func next() {
        // Not while a splat is open: both would need the graphics chip and a lot of memory.
        guard !busy, Stage.shared.file == nil, !queue.isEmpty else { return }
        busy = true
        let f = queue.removeFirst(), s = stem(f), p = Process(), out = Pipe()
        p.executableURL = Bundle.main.executableURL
        p.arguments = ["--cover", f.path, s]
        p.standardOutput = out
        p.standardError = FileHandle.nullDevice
        p.qualityOfService = .utility
        out.fileHandleForReading.readabilityHandler = { h in
            if h.availableData.isEmpty { h.readabilityHandler = nil } else { DispatchQueue.main.async { self.all[f, default: Cover()].picture = NSImage(contentsOfFile: s + ".jpg") } }
        }
        p.terminationHandler = { p in DispatchQueue.main.async {
            self.busy = false
            if p.terminationStatus == 0 { self.all[f, default: Cover()].splats = (try? String(contentsOfFile: s + ".txt", encoding: .utf8)).flatMap { Int($0) } } else { self.all[f, default: Cover()].failed = true }
            self.next()
        } }
        do { try p.run() } catch { busy = false; all[f, default: Cover()].failed = true }
    }
}
