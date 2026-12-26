import AppKit
import CryptoKit
import SwiftUI

/// Makes splats out of videos: on this Mac, on another computer at home, or ready for Google Colab. One at a time.
@MainActor @Observable final class Maker {
    static let shared = Maker()
    enum Place: String, Codable, CaseIterable, Identifiable { case mac = "This Mac", other = "Another Computer", colab = "Google Colab"; var id: Self { self } }
    enum Quality: String, Codable, CaseIterable, Identifiable {
        case quick, good, best
        var id: Self { self }
        var name: String { rawValue.capitalized }
        /// How many photos to take at most, and how wide.
        var photos: Int { switch self { case .quick: 160; case .good: 220; case .best: 300 } }
        var side: Int { switch self { case .quick: 1280; case .good: 1600; case .best: 1920 } }
    }
    struct Job: Codable {
        var name: String, videos: [URL], quality: Quality, place: Place, folder: URL
        /// Set once the photos are chosen: which of them belong to one video.
        var clips: [[Int]]?
        /// The other computer's name for it, once it has everything.
        var remote: String?
    }
    enum Stage: Equatable { case none, working, failed(String), done(URL), colab(URL) }

    private(set) var stage = Stage.none
    private(set) var job: Job?
    private(set) var part = 0.0
    private(set) var say = ""
    private(set) var left: Int?
    /// The window shows the creator instead of the viewer.
    var showing = false
    /// What has been filled in for the next one. It stays while the viewer is looked at.
    var videos: [URL] = []
    var name = ""
    var folder: URL?
    @ObservationIgnored private var task: Task<Void, Never>?
    @ObservationIgnored private var awake: NSObjectProtocol?
    var busy: Bool { stage == .working }

    private init() {
        // one that was stopped by closing the app can go on
        if let d = try? Data(contentsOf: work.appending(path: "job.json")), let j = try? JSONDecoder().decode(Job.self, from: d) { job = j; stage = .failed("It was stopped before it was finished.")
            if j.remote != nil { Task { again() } } // the other computer went on meanwhile
        }
        Tools.shared.place = { [unowned self] in home }
        Tools.shared.look()
    }

    /// Shows the creator, with these videos in it.
    func take(_ all: [URL] = []) {
        showing = true
        for v in all where isVideo(v) && !videos.contains(v) { videos.append(v) }
        if name.isEmpty, let v = videos.first { name = v.deletingPathExtension().lastPathComponent }
    }

    // MARK: where things are kept

    /// Beside the splats when they are on an external disk, to spare the Mac's own. The tools need links, which some disks can't hold.
    var home: URL {
        let fm = FileManager.default
        let out = Library.shared.folders.first { $0.path.hasPrefix("/Volumes/") && fm.isWritableFile(atPath: $0.path) && (try? $0.resourceValues(forKeys: [.volumeSupportsSymbolicLinksKey]).volumeSupportsSymbolicLinks) == true }
        return out?.appending(path: ".maker", directoryHint: .isDirectory) ?? URL.applicationSupportDirectory.appending(path: "Splat Viewer/Maker", directoryHint: .isDirectory)
    }
    private var work: URL { home.appending(path: "work", directoryHint: .isDirectory) }
    // MARK: making

    private func tell(_ p: Double, _ s: String, _ l: Int? = nil) { guard busy else { return }; part = p; say = s; left = l }
    private func keep() { if let job, let d = try? JSONEncoder().encode(job) { try? FileManager.default.createDirectory(at: work, withIntermediateDirectories: true); try? d.write(to: work.appending(path: "job.json")) } }

    func start(_ j: Job) {
        guard !busy else { return }
        try? FileManager.default.removeItem(at: work)
        job = j; keep(); go()
    }
    /// Goes on from the last step that was finished.
    func again() { if job != nil, !busy { go() } }
    private func go() {
        stage = .working; part = 0; say = "Starting"; left = nil
        awake = ProcessInfo.processInfo.beginActivity(options: [.userInitiated, .idleSystemSleepDisabled], reason: "Making a splat")
        task = Task {
            do {
                let end = try await make()
                stage = end
                if case .done(let f) = end { Library.shared.look(); Covers.shared.want(f) }
                try? FileManager.default.removeItem(at: work); if case .colab = end {} else if !showing { NSApp.requestUserAttention(.informationalRequest) }
            } catch is CancellationError { stage = .none; job = nil; try? FileManager.default.removeItem(at: work) } catch { stage = .failed(error.localizedDescription) }
            left = nil
            if let awake { ProcessInfo.processInfo.endActivity(awake) }; awake = nil
        }
    }
    func cancel() {
        if busy { task?.cancel(); say = "Stopping"; left = nil } else { forget() }
    }
    /// Clears a finished or failed one away.
    func forget() {
        guard !busy else { return }
        if case .failed = stage, let id = job?.remote { Task { try? await Paired.now?.drop(id) } }
        if case .failed = stage { try? FileManager.default.removeItem(at: work) }
        stage = .none; job = nil
    }

    private func make() async throws -> Stage {
        guard var j = job else { return .none }
        let fm = FileManager.default, photos = work.appending(path: "photos"), first = j.place == .mac ? 0.04 : 0.1
        guard fm.isWritableFile(atPath: j.folder.path) else { throw Trouble("“\(j.folder.lastPathComponent)” isn’t available. Connect the disk it’s on.") }
        if j.place != .other, !Tools.shared.ready { throw Trouble("The tools aren’t installed on this Mac yet.") }
        if j.clips == nil {
            tell(0, "Choosing the sharpest photos")
            try? fm.removeItem(at: photos)
            var seconds = 0.0
            for v in j.videos { seconds += try await length(v) }
            let count = min(j.quality.photos, max(40, Int(seconds * 4)))
            let clips = try await Frames.pick(j.videos, into: photos, count: count, side: j.quality.side) { p in Task { @MainActor in self.tell(p * first, "Choosing the sharpest photos") } }
            j.clips = clips.map { [$0.start, $0.end] }; job = j; keep()
        }
        let clips = String(decoding: try JSONEncoder().encode(j.clips!), as: UTF8.self)
        switch j.place {
        case .mac:
            let out = Self.free(j.folder, j.name, "ply")
            try await run([photos.path, out.path, "--quality", j.quality.rawValue, "--clips", clips], from: first)
            return .done(out)
        case .colab:
            try await run([photos.path, work.appending(path: "unused.ply").path, "--quality", j.quality.rawValue, "--clips", clips, "--only-cameras"], from: first, to: 0.95)
            tell(0.95, "Packing it for Colab")
            let set = work.appending(path: "dataset"), out = Self.free(j.folder, "\(j.name) for Colab", "zip"), part = work.appending(path: "pack.zip")
            try JSONSerialization.data(withJSONObject: ["name": j.name, "quality": j.quality.rawValue]).write(to: set.appending(path: "splat.json"))
            try? fm.removeItem(at: part)
            _ = try await command("/usr/bin/ditto", ["-c", "-k", "--norsrc", set.path, part.path])
            try fm.moveItem(at: part, to: out)
            return .colab(out)
        case .other:
            guard let pair = Paired.now else { throw Trouble("Enter the other computer’s address and code first.") }
            if j.remote == nil {
                let all = try fm.contentsOfDirectory(at: photos, includingPropertiesForKeys: nil).filter { $0.pathExtension == "jpg" }.sorted { $0.path < $1.path }
                let id = try await pair.new(name: j.name, quality: j.quality.rawValue, clips: j.clips!)
                do {
                    for (n, f) in all.enumerated() {
                        try Task.checkCancellation()
                        tell(first + 0.05 * Double(n) / Double(all.count), "Sending the photos to \(pair.name)")
                        try await pair.send(photo: f, to: id)
                    }
                    try await pair.start(id)
                } catch { await Task.detached { try? await pair.drop(id) }.value; throw error }
                j.remote = id; job = j; keep()
            } else { try? await pair.start(j.remote!) } // does nothing if it is at work already
            let id = j.remote!, from = first + 0.05
            var lost = Date.distantFuture
            while true {
                let s: Paired.State
                do { s = try await pair.state(id); lost = .distantFuture } catch is CancellationError { await Task.detached { try? await pair.drop(id) }.value; throw CancellationError() } catch let e as Paired.Gone { j.remote = nil; job = j; keep(); throw e } catch {
                    // it goes on working there while this Mac can't reach it
                    if lost == .distantFuture { lost = .now.addingTimeInterval(600) } else if Date.now > lost { throw error }
                    tell(part, "Waiting for \(pair.name) to answer"); try? await Task.sleep(for: .seconds(5)); continue
                }
                switch s.state {
                case "done":
                    let out = Self.free(j.folder, j.name, "ply"), half = work.appending(path: "splat.ply")
                    tell(0.95, "Fetching the splat")
                    try await pair.fetch(id, size: s.size ?? 0, sum: s.sha256 ?? "", to: half) { p in Task { @MainActor in self.tell(0.95 + 0.05 * p, "Fetching the splat") } }
                    try fm.moveItem(at: half, to: out)
                    try? await pair.drop(id)
                    return .done(out)
                case "failed": throw Trouble(s.say ?? "The other computer stopped.")
                default: tell(from + (0.95 - from) * (s.part ?? 0), s.say ?? "Working", s.left)
                }
                do { try await Task.sleep(for: .seconds(2)) } catch { await Task.detached { try? await pair.drop(id) }.value; throw error }
            }
        }
    }
    private func length(_ v: URL) async throws -> Double {
        guard FileManager.default.isReadableFile(atPath: v.path) else { throw Trouble("“\(v.lastPathComponent)” isn’t there any more, or can’t be opened.") }
        return try await Frames.length(v)
    }
    /// A name that isn't taken.
    static func free(_ folder: URL, _ name: String, _ kind: String) -> URL {
        var n = 1, u = folder.appending(path: "\(name).\(kind)")
        while FileManager.default.fileExists(atPath: u.path) { n += 1; u = folder.appending(path: "\(name) \(n).\(kind)") }
        return u
    }
    /// Runs make.py and passes on how it is going.
    private func run(_ words: [String], from a: Double, to b: Double = 1) async throws {
        let p = Tools.process("make.py", words + ["--work", work.path, "--with-parent"], home: home), out = Pipe(), hold = Pipe()
        p.standardOutput = out; p.standardInput = hold; p.standardError = FileHandle.nullDevice
        try p.run()
        var trouble: String?, done = false
        // it stops, with all its tools, as soon as `hold` is closed; also when this app ends in any way
        await withTaskCancellationHandler {
            for await line in lines(of: out.fileHandleForReading) {
                guard let w = try? JSONSerialization.jsonObject(with: Data(line.utf8)) as? [String: Any] else { continue }
                if let t = w["trouble"] as? String { trouble = t } else if w["done"] != nil { done = true } else if let q = w["part"] as? Double { tell(a + (b - a) * q, w["say"] as? String ?? "", w["left"] as? Int) }
            }
        } onCancel: { try? hold.fileHandleForWriting.close() }
        try? hold.fileHandleForWriting.close()
        // its folder may be deleted next
        await Task.detached { for _ in 0..<100 where p.isRunning { try? await Task.sleep(for: .milliseconds(50)) } }.value
        try Task.checkCancellation()
        if !done { throw Trouble(trouble ?? "It stopped before it was finished. You can try again.") }
    }
}

