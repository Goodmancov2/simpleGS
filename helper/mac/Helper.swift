import AppKit
import SwiftUI

/// What helper.py says: how to reach this Mac, and every splat that was handed in.
struct Said: Decodable {
    struct Splat: Decodable, Identifiable {
        let id: String, photo: String, name: String, quality: String, state: String, say: String
        let part: Double, left: Int?, photos: Int?, placed: Int?, step: Int?, steps: Int?, splats: Int?, size: Int?, started: Double?, took: Int?
    }
    struct Past: Decodable { let name: String, quality: String, photos: Int?, splats: Int?, size: Int?, took: Int?, ended: Double? }
    let address: String, code: String, jobs: [Splat], past: [Past]
}

/// Runs helper.py for as long as the app is open.
@MainActor @Observable final class Helper {
    static let shared = Helper()
    private(set) var said: Said?
    private(set) var trouble: String?
    @ObservationIgnored private var process: Process?
    @ObservationIgnored private var hold: Pipe?
    var working: Said.Splat? { said?.jobs.first { $0.state == "working" } }

    /// Where the tools and the splats in the making are kept.
    var folder: URL {
        get { UserDefaults.standard.string(forKey: "folder").map { URL(filePath: $0, directoryHint: .isDirectory) } ?? URL.applicationSupportDirectory.appending(path: "Splat Helper", directoryHint: .isDirectory) }
        set { UserDefaults.standard.set(newValue.path(percentEncoded: false), forKey: "folder"); Tools.shared.look() }
    }
    private init() { Tools.shared.place = { [unowned self] in folder }; Tools.shared.look() }

    func start() {
        guard process == nil, Tools.shared.ready else { return }
        let out = Pipe(), hold = Pipe(), p = Tools.process("helper.py", ["--folder", folder.appending(path: "splats").path, "--with-parent"], home: folder)
        p.standardOutput = out; p.standardInput = hold; p.standardError = FileHandle.nullDevice
        trouble = nil
        do { try p.run() } catch { trouble = "It didn’t start: \(error.localizedDescription)"; return }
        process = p; self.hold = hold
        Task {
            for await line in lines(of: out.fileHandleForReading) {
                struct Bad: Decodable { let trouble: String }
                let d = Data(line.utf8), read = JSONDecoder()
                if let t = try? read.decode(Bad.self, from: d) { trouble = t.trouble } else if process === p, let s = try? read.decode(Said.self, from: d) { said = s }
            }
            if process === p { process = nil; self.hold = nil; said = nil; if trouble == nil { trouble = "It stopped." } }
        }
    }
    func stop() { try? hold?.fileHandleForWriting.close(); process = nil; hold = nil; said = nil }
    private func ask(_ what: [String: Any]) { if let d = try? JSONSerialization.data(withJSONObject: what) { try? hold?.fileHandleForWriting.write(contentsOf: d + Data("\n".utf8)) } }
    func drop(_ id: String) { ask(["drop": id]) }
    func clear() { ask(["clear": true]) }
    func newCode() { ask(["new code": true]) }

    /// Takes away everything this app has put on the Mac, and then itself.
    func remove() {
        stop()
        Tools.shared.uninstall()
        try? FileManager.default.removeItem(at: folder.appending(path: "splats"))
        // the folder itself only if nothing of anyone else's is in it
        if let left = try? FileManager.default.contentsOfDirectory(atPath: folder.path), left.allSatisfy({ $0 == ".DS_Store" }) { try? FileManager.default.removeItem(at: folder) }
        if let id = Bundle.main.bundleIdentifier { UserDefaults.standard.removePersistentDomain(forName: id) }
        NSWorkspace.shared.recycle([Bundle.main.bundleURL]) { _, _ in Task { @MainActor in NSApp.terminate(nil) } }
    }
}
