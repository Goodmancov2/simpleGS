import CryptoKit
import SwiftUI
import Synchronization

/// COLMAP, Brush and Python, which make the splats: putting them in a folder, running them, and taking them away again.
@MainActor @Observable final class Tools {
    static let shared = Tools()
    /// Where they are kept. Each app says so when it starts.
    @ObservationIgnored var place: () -> URL = { URL.temporaryDirectory }
    var home: URL { place() }
    static let code = Bundle.main.resourceURL!.appending(path: "maker")
    static func python(_ home: URL) -> URL { home.appending(path: "env/bin/python") }
    /// A tool of ours, ready to run.
    static func process(_ script: String, _ words: [String], home: URL) -> Process {
        let p = Process()
        p.executableURL = python(home)
        // -B: nothing may be written into the app itself, which is signed
        p.arguments = ["-B", code.appending(path: script).path] + words
        p.environment = ProcessInfo.processInfo.environment.merging(["SPLAT_TOOLS": home.appending(path: "tools").path, "PYTHONUTF8": "1"]) { $1 }
        p.currentDirectoryURL = home
        return p
    }

    private struct Tool { let name: String, link: String, sum: String, size: Int }
    private static let set = "1"
    private static let list = [
        Tool(name: "COLMAP", link: "https://github.com/colmap/colmap/releases/download/4.2.1/colmap-arm64-macos.zip", sum: "1fe9d65bddd61e0598f3087641cb14c4d4d4c74529e9f58911e8a5238a140a04", size: 83_073_913),
        Tool(name: "Brush", link: "https://github.com/ArthurBrussee/brush/releases/download/v0.3.0/brush-app-aarch64-apple-darwin.tar.xz", sum: "65b2631398c839be3c1d4d7160fe2326389dec87830aac0710985e6690a1048c", size: 41_447_012),
        Tool(name: "uv", link: "https://github.com/astral-sh/uv/releases/download/0.14.0/uv-aarch64-apple-darwin.tar.gz", sum: "9f29a3f22aff771cb5695eb5e3f77e359177e6d09ea0278b0aa3928ec6b63fb1", size: 14_761_448),
    ]
    private(set) var ready = false
    /// How far installing is, and what it is doing. Nothing if it isn't.
    private(set) var installing: (part: Double, say: String)?
    private(set) var trouble: String?
    @ObservationIgnored private var installer: Task<Void, Never>?
    private static func installed(_ home: URL) -> Bool { (try? String(contentsOf: home.appending(path: "ready"), encoding: .utf8)) == set && FileManager.default.isExecutableFile(atPath: python(home).path) }
    func look() { if installing == nil { ready = Self.installed(home) } }

    func install() {
        guard installing == nil else { return }
        trouble = nil; installing = (0, "Starting")
        let home = home
        installer = Task {
            do { try await put(home); ready = true } catch is CancellationError {} catch { trouble = error.localizedDescription }
            installing = nil
        }
    }
    func stop() { installer?.cancel() }
    func uninstall() { guard installing == nil else { return }; for f in ["ready", "tools", "env", "python", "cache", "target"] { try? FileManager.default.removeItem(at: home.appending(path: f)) }; ready = false }

    private func put(_ home: URL) async throws {
        let fm = FileManager.default
        // away from the window: macOS may ask first whether the app may use that disk, and waits here for the answer
        try await Task.detached { try FileManager.default.createDirectory(at: home, withIntermediateDirectories: true); _ = try FileManager.default.contentsOfDirectory(atPath: home.path) }.value
        let room = try home.resourceValues(forKeys: [.volumeAvailableCapacityForImportantUsageKey, .volumeAvailableCapacityKey])
        guard max(Int(room.volumeAvailableCapacityForImportantUsage ?? 0), room.volumeAvailableCapacity ?? 0) > 3_000_000_000 else { throw Trouble("There isn’t enough room on the disk. The tools and a splat in the making need about 3 GB.") }
        for f in ["ready", "tools", "env", "cache"] { try? fm.removeItem(at: home.appending(path: f)) }
        defer { try? fm.removeItem(at: home.appending(path: "cache")) }
        try fm.createDirectory(at: home.appending(path: "tools"), withIntermediateDirectories: true); try fm.createDirectory(at: home.appending(path: "cache"), withIntermediateDirectories: true)
        // for trying this out without the internet: a folder that has the downloads already
        let kept = ProcessInfo.processInfo.environment["SPLAT_DOWNLOADS"].map { URL(filePath: $0) }
        let all = Double(Self.list.map(\.size).reduce(0, +))
        var before = 0.0
        for t in Self.list {
            let u = URL(string: t.link)!, to = home.appending(path: "cache/\(u.lastPathComponent)"), from = before
            installing = (from / all * 0.7, "Downloading \(t.name)")
            if let k = kept?.appending(path: u.lastPathComponent), fm.fileExists(atPath: k.path) { try fm.copyItem(at: k, to: to) } else {
                try await Fetch.get(URLRequest(url: u), size: t.size, to: to) { p in Task { @MainActor in if self.installing != nil { self.installing = ((from + p * Double(t.size)) / all * 0.7, "Downloading \(t.name)") } } }
            }
            guard try await Task.detached(operation: { try sha256(of: to) }).value == t.sum else { throw Trouble("The download of \(t.name) was damaged. Try again.") }
            before += Double(t.size)
        }
        installing = (0.72, "Unpacking")
        let tools = home.appending(path: "tools"), cache = home.appending(path: "cache")
        for t in Self.list {
            let f = cache.appending(path: URL(string: t.link)!.lastPathComponent).path, to = tools.appending(path: t.name.lowercased())
            try fm.createDirectory(at: to, withIntermediateDirectories: true)
            if f.hasSuffix(".zip") { _ = try await command("/usr/bin/ditto", ["-x", "-k", f, to.path]) } else { _ = try await command("/usr/bin/tar", ["-xf", f, "-C", to.path]) }
            // COLMAP comes as a zip in a zip
            for z in (try? fm.contentsOfDirectory(at: to, includingPropertiesForKeys: nil))?.filter({ $0.pathExtension == "zip" }) ?? [] { _ = try await command("/usr/bin/ditto", ["-x", "-k", z.path, to.path]); try? fm.removeItem(at: z) }
        }
        let uv = ProcessInfo.processInfo.environment["SPLAT_UV"] ?? tools.appending(path: "uv/uv-aarch64-apple-darwin/uv").path
        let own = ["UV_CACHE_DIR": cache.path, "UV_PYTHON_INSTALL_DIR": home.appending(path: "python").path, "UV_NO_CONFIG": "1"].merging(ProcessInfo.processInfo.environment.filter { $0.key.hasPrefix("UV_") }) { $1 }
        installing = (0.78, "Downloading Python")
        _ = try await command(uv, ["venv", "--no-project", "--python", "3.13", "--managed-python", home.appending(path: "env").path], own)
        installing = (0.88, "Downloading what Python needs")
        _ = try await command(uv, ["pip", "install", "--python", Self.python(home).path, "--only-binary", ":all:", "--link-mode", "copy", "numpy==2.5.4", "opencv-python-headless==5.1.0.95"], own)
        installing = (0.97, "Trying it out")
        _ = try await command(Self.python(home).path, ["-B", "-c", "import numpy, cv2"])
        _ = try await command(tools.appending(path: "colmap/COLMAP.app/Contents/MacOS/colmap").path, ["help"])
        _ = try await command(tools.appending(path: "brush/brush-app-aarch64-apple-darwin/brush_app").path, ["--help"])
        try Task.checkCancellation()
        try Self.set.write(to: home.appending(path: "ready"), atomically: true, encoding: .utf8)
    }
}

struct Trouble: LocalizedError { let errorDescription: String?; init(_ s: String) { errorDescription = s } }

/// "About 12 minutes left"
func timeLeft(_ s: Int) -> String { s < 60 ? "Less than a minute left" : "About \(Duration.seconds((s + 30) / 60 * 60).formatted(.units(allowed: [.hours, .minutes], width: .wide))) left" }

/// What a program says, line by line. FileHandle.bytes would do, but it reads all pipes in turn: a silent one holds up the others.
func lines(of h: FileHandle) -> AsyncStream<String> {
    AsyncStream { c in
        Thread.detachNewThread {
            var rest = Data()
            while true {
                let d = h.availableData
                if d.isEmpty { break }
                rest.append(d)
                while let i = rest.firstIndex(of: 10) { c.yield(String(decoding: rest[rest.startIndex..<i], as: UTF8.self)); rest = Data(rest[rest.index(after: i)...]) }
            }
            c.finish()
        }
    }
}
func sha256(of f: URL) throws -> String {
    let h = try FileHandle(forReadingFrom: f); defer { try? h.close() }
    var s = SHA256()
    while try autoreleasepool(invoking: { let d = try h.read(upToCount: 1 << 22) ?? Data(); s.update(data: d); return !d.isEmpty }) {}
    return s.finalize().map { String(format: "%02x", $0) }.joined()
}
/// Runs a program to its end. Fails with the last thing it said.
@discardableResult func command(_ path: String, _ words: [String], _ more: [String: String] = [:]) async throws -> String {
    let p = Process(), out = Pipe()
    p.executableURL = URL(filePath: path); p.arguments = words; p.standardOutput = out; p.standardError = out; p.standardInput = FileHandle.nullDevice
    p.environment = ProcessInfo.processInfo.environment.merging(more) { $1 }
    let reader = Task.detached { out.fileHandleForReading.readDataToEndOfFile() }
    // waitUntilExit can miss the end of a program that is very quick
    try await withTaskCancellationHandler {
        try await withCheckedThrowingContinuation { (c: CheckedContinuation<Void, Error>) in
            p.terminationHandler = { _ in c.resume() }
            do { try p.run() } catch { p.terminationHandler = nil; try? out.fileHandleForWriting.close(); c.resume(throwing: error) }
        }
    } onCancel: { if p.isRunning { p.terminate() } }
    let said = String(decoding: await reader.value, as: UTF8.self)
    try Task.checkCancellation()
    guard p.terminationStatus == 0 else { throw Trouble("\((path as NSString).lastPathComponent) didn’t work: \(said.split(separator: "\n").suffix(3).joined(separator: " ").prefix(300))") }
    return said
}

/// One download, written where it is going to stay. (macOS's own way puts it on the Mac's disk first.)
/// Downloads to a file, bit by bit.
final class Fetch: NSObject, URLSessionDataDelegate {
    var task: URLSessionDataTask?
    private let size: Int, to: URL, part: @Sendable (Double) -> Void, done: @Sendable (String?) -> Void
    private var file: FileHandle?, had = 0, all = 0, last = 0.0, wrong: String?
    init(size: Int, to: URL, part: @escaping @Sendable (Double) -> Void, done: @escaping @Sendable (String?) -> Void) { self.size = size; self.to = to; self.part = part; self.done = done }
    /// The same, to wait for. What was fetched so far is removed if it doesn't work out.
    static func get(_ r: URLRequest, size: Int, to: URL, part: @escaping @Sendable (Double) -> Void) async throws {
        var f: Fetch?
        let box = Mutex<Fetch?>(nil)
        defer { _ = f }
        let wrong: String? = await withTaskCancellationHandler {
            await withCheckedContinuation { c in f = Fetch(size: size, to: to, part: part) { c.resume(returning: $0) }; box.withLock { $0 = f }; f!.start(r); if Task.isCancelled { f!.task?.cancel() } }
        } onCancel: { box.withLock { $0?.task?.cancel() } }
        if Task.isCancelled || wrong != nil { try? FileManager.default.removeItem(at: to) }
        try Task.checkCancellation()
        if let wrong { throw Trouble(wrong + (wrong.hasSuffix(".") ? "" : ".")) }
    }
    func start(_ u: URL) { start(URLRequest(url: u)) }
    func start(_ u: URLRequest) {
        let c = URLSessionConfiguration.ephemeral
        c.httpAdditionalHeaders = ["User-Agent": "Splat Viewer"]; c.urlCache = nil
        let s = URLSession(configuration: c, delegate: self, delegateQueue: nil)
        task = s.dataTask(with: u); task?.resume(); s.finishTasksAndInvalidate()
    }
    func urlSession(_ s: URLSession, dataTask t: URLSessionDataTask, didReceive r: URLResponse, completionHandler go: @escaping (URLSession.ResponseDisposition) -> Void) {
        let code = (r as? HTTPURLResponse)?.statusCode ?? 200
        if code != 200 { wrong = code == 404 ? "This file is no longer there. Refresh the list." : "The other side answered with an error (\(code))"; return go(.cancel) }
        all = r.expectedContentLength > 0 ? Int(r.expectedContentLength) : size
        FileManager.default.createFile(atPath: to.path, contents: nil)
        file = try? FileHandle(forWritingTo: to)
        if file == nil { wrong = "The download couldn’t be saved" }
        go(file == nil ? .cancel : .allow)
    }
    func urlSession(_ s: URLSession, dataTask t: URLSessionDataTask, didReceive d: Data) {
        do { try file?.write(contentsOf: d) } catch { wrong = "The download couldn’t be saved"; t.cancel(); return }
        had += d.count
        let p = min(1, Double(had) / Double(max(1, all)))
        if p - last > 0.005 { last = p; part(p) }
    }
    func urlSession(_ s: URLSession, task: URLSessionTask, didCompleteWithError e: Error?) { try? file?.close(); done(wrong ?? (e == nil ? nil : "The download was interrupted")) }
}
