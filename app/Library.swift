import AppKit
import SwiftUI
import UniformTypeIdentifiers

struct Splat: Identifiable, Hashable {
    let url: URL, size: Int, date: Date
    var id: URL { url }
    var name: String { url.deletingPathExtension().lastPathComponent }
}
struct Folder: Identifiable, Hashable { let url: URL, count: Int; var id: URL { url }; var name: String { url.lastPathComponent } }
enum Place: Hashable { case recent, folder(URL), repo(Repo) }
enum Step: Hashable { case folder(URL), splat(URL) }
enum Order: String, CaseIterable, Identifiable { case name = "Name", date = "Date Modified", size = "Size"; var id: Self { self } }

let kinds: Set<String> = ["splatscene", "ply", "spz", "splat"]

/// The folders being browsed, what is in them, and where the window is.
@Observable final class Library {
    static let shared = Library()
    private(set) var folders: [URL]
    private(set) var recent: [URL]
    var place: Place? { didSet { if place != oldValue { path = []; selected = nil } } }
    var path: [Step] = [] {
        didSet {
            guard path != oldValue else { return }
            if case .splat(let f)? = path.last { Stage.shared.open(f); note(f) } else { Stage.shared.close(); Covers.shared.next() }
        }
    }
    var selected: URL?
    var showingHelp = false
    var renaming: Splat?
    /// Goes up when the folders should be read again.
    private(set) var looks = 0

    private init() {
        let d = UserDefaults.standard
        let home = Bundle.main.bundleURL.deletingLastPathComponent()
        folders = d.stringArray(forKey: "folders")?.map { URL(filePath: $0, directoryHint: .isDirectory) } ?? (home.path == "/Applications" ? [] : [home])
        recent = (d.stringArray(forKey: "recent") ?? []).map { URL(filePath: $0) }.filter { FileManager.default.fileExists(atPath: $0.path) }
        place = folders.first.map(Place.folder) ?? .recent
    }
    private func keep() { UserDefaults.standard.set(folders.map(\.path), forKey: "folders"); UserDefaults.standard.set(recent.map(\.path), forKey: "recent") }
    private func note(_ f: URL) { recent.removeAll { $0 == f }; recent.insert(f, at: 0); recent = Array(recent.prefix(24)); keep() }
    func look() { looks += 1 }

    /// A file or folder from Finder, a drop or a dialog.
    func take(_ u: URL) {
        let u = u.standardizedFileURL
        if isVideo(u) { MainActor.assumeIsolated { Maker.shared.take([u]) }; return }
        if (try? u.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) == true { add(u) } else { open(u) }
    }
    func open(_ f: URL) {
        MainActor.assumeIsolated { Maker.shared.showing = false }
        if case .splat? = path.last { path[path.count - 1] = .splat(f) } else { path.append(.splat(f)) }
    }
    func add(_ f: URL) {
        let f = URL(filePath: f.path, directoryHint: .isDirectory)
        if !folders.contains(where: { $0.path == f.path }) { folders.append(f); keep() }
        place = .folder(folders.first { $0.path == f.path }!)
    }
    func remove(_ f: URL) { folders.removeAll { $0 == f }; keep(); if place == .folder(f) { place = folders.first.map(Place.folder) ?? .recent } }
    func move(_ from: IndexSet, _ to: Int) { folders.move(fromOffsets: from, toOffset: to); keep() }

    func askForFile() {
        let p = NSOpenPanel()
        p.allowedContentTypes = kinds.compactMap { UTType(filenameExtension: $0) }
        if p.runModal() == .OK, let u = p.url { take(u) }
    }
    func askForFolder() {
        let p = NSOpenPanel()
        p.canChooseDirectories = true; p.canChooseFiles = false; p.prompt = "Add"
        if p.runModal() == .OK, let u = p.url { take(u) }
    }
    func askForName() { renaming = selected.flatMap(Self.splat) }
    /// Returns what went wrong, if anything.
    func rename(_ s: Splat, to name: String) -> String? {
        let name = name.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !name.isEmpty, name != s.name else { return nil }
        guard !name.contains("/"), !name.hasPrefix(".") else { return "A name can’t contain “/” or start with a full stop." }
        let to = s.url.deletingLastPathComponent().appending(path: "\(name).\(s.url.pathExtension)")
        do { try FileManager.default.moveItem(at: s.url, to: to) } catch { return error.localizedDescription }
        engine_renamed(s.url.path, to.path)
        Covers.shared.renamed(s.url, to); Luts.shared.renamed(s.url, to)
        recent = recent.map { $0 == s.url ? to : $0 }; keep()
        selected = to; look()
        return nil
    }

    // MARK: reading folders

    private static let keys: [URLResourceKey] = [.fileSizeKey, .contentModificationDateKey, .isDirectoryKey, .isPackageKey]
    static func splat(_ u: URL) -> Splat? {
        guard kinds.contains(u.pathExtension.lowercased()), let v = try? u.resourceValues(forKeys: Set(keys)), v.isDirectory != true else { return nil }
        if u.pathExtension.lowercased() == "ply" {
            // many .ply files are ordinary 3D models
            guard let h = try? FileHandle(forReadingFrom: u), let d = try? h.read(upToCount: 4096), d.range(of: Data("f_dc_0".utf8)) != nil else { return nil }
        }
        return Splat(url: u, size: v.fileSize ?? 0, date: v.contentModificationDate ?? .distantPast)
    }
    static func read(_ files: [URL]) async -> [Splat] { await Task.detached { files.compactMap(splat) }.value }
    /// The splats in a folder, and the folders in it that have splats somewhere inside. Nothing if the folder is not there.
    static func read(folder: URL) async -> (folders: [Folder], splats: [Splat])? {
        await Task.detached {
            let fm = FileManager.default
            guard let all = try? fm.contentsOfDirectory(at: folder, includingPropertiesForKeys: keys, options: .skipsHiddenFiles) else { return nil }
            let inside = all.filter { let v = try? $0.resourceValues(forKeys: Set(keys)); return v?.isDirectory == true && v?.isPackage != true }.compactMap { d -> Folder? in
                guard let e = fm.enumerator(at: d, includingPropertiesForKeys: nil, options: [.skipsHiddenFiles, .skipsPackageDescendants]) else { return nil }
                var n = 0, seen = 0
                for case let u as URL in e {
                    if e.level > 4 { e.skipDescendants() }
                    if kinds.contains(u.pathExtension.lowercased()) { n += 1 }
                    seen += 1
                    if seen > 20_000 { break }
                }
                return n > 0 ? Folder(url: d, count: n) : nil
            }
            return (inside.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }, all.compactMap(splat))
        }.value
    }
}
