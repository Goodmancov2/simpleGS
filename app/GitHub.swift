import AppKit
import SwiftUI
import Synchronization

struct Repo: Hashable, Codable, Identifiable {
    let owner: String, name: String
    var id: String { "\(owner)/\(name)".lowercased() }
    var page: URL { URL(string: "https://github.com/\(owner)/\(name)")! }
    init(owner: String, name: String) { self.owner = owner; self.name = name }
    /// From a link, or from "owner/name".
    init?(_ text: String) {
        var t = text.trimmingCharacters(in: .whitespacesAndNewlines)
        for p in ["https://", "http://", "git@", "www."] where t.lowercased().hasPrefix(p) { t.removeFirst(p.count) }
        if let r = t.range(of: "github.com", options: [.caseInsensitive, .anchored]) { t = String(t[r.upperBound...]); if t.first == "/" || t.first == ":" { t.removeFirst() } }
        let w = t.split(separator: "/").map(String.init)
        guard w.count >= 2 else { return nil }
        let name = w[1].split(whereSeparator: { "?#".contains($0) }).first.map { $0.hasSuffix(".git") ? String($0.dropLast(4)) : String($0) } ?? ""
        let fine = { (s: String) in !s.isEmpty && s != "." && s != ".." && s.allSatisfy { $0.isASCII && ($0.isLetter || $0.isNumber || "-_.".contains($0)) } }
        guard fine(w[0]), fine(name) else { return nil }
        self.init(owner: w[0], name: name)
    }
}

/// A splat in a repository: one of its files, or something attached to a release.
struct Remote: Identifiable, Hashable {
    let repo: Repo, path: String, release: String?, size: Int, version: String, link: URL
    var id: String { "\(repo.id)|\(release ?? "")|\(path)" }
    var name: String { ((path as NSString).lastPathComponent as NSString).deletingPathExtension }
}

struct Trouble: LocalizedError { let errorDescription: String?; init(_ s: String) { errorDescription = s } }

/// Repositories in the sidebar, what is in them, and what has been fetched. Only public ones: the app does not sign in.
@MainActor @Observable final class GitHub {
    static let shared = GitHub()
    private(set) var repos: [Repo]
    private(set) var lists: [Repo: [Remote]] = [:]
    /// How far each download is, 0 to 1.
    private(set) var going: [String: Double] = [:]
    private(set) var troubles: [String: String] = [:]
    /// The version of each file that was fetched, by where it is kept.
    private var versions: [String: String]
    var adding = false
    @ObservationIgnored private var fetches: [String: Fetch] = [:]
    @ObservationIgnored private var looked: [Repo: Date] = [:]
    @ObservationIgnored private let session: URLSession = { let c = URLSessionConfiguration.ephemeral; c.httpAdditionalHeaders = ["User-Agent": "Splat Viewer"]; c.timeoutIntervalForRequest = 30; return URLSession(configuration: c) }()

    private init() {
        let d = UserDefaults.standard
        repos = (d.stringArray(forKey: "repositories") ?? []).compactMap { Repo($0) }
        versions = d.dictionary(forKey: "fetched") as? [String: String] ?? [:]
    }
    private func keep() { UserDefaults.standard.set(repos.map { "\($0.owner)/\($0.name)" }, forKey: "repositories") }
    /// Looks at the repository first, so that a wrong link is found out at once.
    func add(_ r: Repo) async throws {
        if let old = repos.first(where: { $0.id == r.id }) { Library.shared.place = .repo(old); return }
        lists[r] = try await read(r); looked[r] = .now
        repos.append(r); keep()
        Library.shared.place = .repo(r)
    }
    func remove(_ r: Repo) { repos.removeAll { $0 == r }; lists[r] = nil; keep(); if Library.shared.place == .repo(r) { Library.shared.place = Library.shared.folders.first.map(Place.folder) ?? .recent } }
    func move(_ from: IndexSet, _ to: Int) { repos.move(fromOffsets: from, toOffset: to); keep() }
    /// GitHub allows 60 questions an hour, so a list is good for ten minutes unless asked for.
    func look(_ r: Repo, now: Bool = false) async throws {
        if !now, lists[r] != nil, let t = looked[r], t.timeIntervalSinceNow > -600 { return }
        lists[r] = try await read(r); looked[r] = .now
    }

    // MARK: asking GitHub

    private func ask(_ path: String, _ r: Repo) async throws -> Data {
        let (d, a): (Data, URLResponse)
        do { (d, a) = try await session.data(from: URL(string: "https://api.github.com/repos/\(r.owner)/\(r.name)/\(path)")!) } catch let e as URLError where e.code == .cancelled { throw CancellationError() } catch { throw Trouble("GitHub can’t be reached. Check your internet connection.") }
        let h = a as? HTTPURLResponse
        switch h?.statusCode ?? 200 {
        case 200: return d
        case 404: throw Trouble("There’s no public repository called “\(r.owner)/\(r.name)”. Private ones can’t be added.")
        case 409: return Data(#"{"tree":[]}"#.utf8) // nothing in it yet
        case 403, 429:
            let t = h?.value(forHTTPHeaderField: "x-ratelimit-reset").flatMap(Double.init).map { Date(timeIntervalSince1970: $0).formatted(date: .omitted, time: .shortened) }
            throw Trouble("GitHub has had too many requests from this connection. Try again \(t.map { "after \($0)" } ?? "in an hour").")
        default: throw Trouble("GitHub answered with an error (\(h?.statusCode ?? 0)). Try again later.")
        }
    }
    private func read(_ r: Repo) async throws -> [Remote] {
        struct Tree: Decodable { struct File: Decodable { let path: String, type: String, sha: String, size: Int? }; let tree: [File] }
        struct Release: Decodable { struct File: Decodable { let id: Int, name: String, size: Int, updated_at: String, browser_download_url: URL }; let name: String?, tag_name: String, assets: [File] }
        async let a = ask("git/trees/HEAD?recursive=1", r), b = ask("releases?per_page=30", r)
        let (files, releases): ([Tree.File], [Release])
        do { (files, releases) = (try JSONDecoder().decode(Tree.self, from: await a).tree, try JSONDecoder().decode([Release].self, from: await b)) } catch is DecodingError { throw Trouble("GitHub’s answer couldn’t be understood. Try again later.") }
        let ours = { (n: String) in kinds.contains((n as NSString).pathExtension.lowercased()) }
        var out: [Remote] = []
        for f in files where f.type == "blob" && ours(f.path) && !f.path.split(separator: "/").contains("..") {
            let p = f.path.split(separator: "/").map { $0.addingPercentEncoding(withAllowedCharacters: .alphanumerics.union(.init(charactersIn: "-_.~"))) ?? "" }.joined(separator: "/")
            out.append(Remote(repo: r, path: f.path, release: nil, size: f.size ?? 0, version: f.sha, link: URL(string: "https://raw.githubusercontent.com/\(r.owner)/\(r.name)/HEAD/\(p)")!))
        }
        for l in releases { for f in l.assets where ours(f.name) && !f.name.contains("/") { out.append(Remote(repo: r, path: f.name, release: l.tag_name, size: f.size, version: "\(f.id) \(f.updated_at)", link: f.browser_download_url)) } }
        return await withTaskGroup(of: (Int, Remote?).self) { g in
            for (i, f) in out.enumerated() { g.addTask { (i, await self.checked(f)) } }
            var kept: [(Int, Remote)] = []
            for await (i, f) in g { if let f { kept.append((i, f)) } }
            return kept.sorted { $0.0 < $1.0 }.map(\.1)
        }
    }
    /// Big files are often kept elsewhere (Git LFS), with a note in their place. And many .ply files are ordinary 3D models.
    private func checked(_ f: Remote) async -> Remote? {
        let note = f.release == nil && f.size < 1024, model = f.path.lowercased().hasSuffix(".ply")
        guard note || model else { return f }
        func start(_ u: URL) async -> Data? { var q = URLRequest(url: u); q.setValue("bytes=0-4095", forHTTPHeaderField: "Range"); return try? await session.data(for: q).0 }
        guard var d = await start(f.link) else { return f }
        var f = f
        if let t = String(data: d, encoding: .utf8), t.hasPrefix("version https://git-lfs") {
            let size = t.split(separator: "\n").first { $0.hasPrefix("size ") }.flatMap { Int($0.dropFirst(5)) } ?? 0
            f = Remote(repo: f.repo, path: f.path, release: nil, size: size, version: f.version, link: URL(string: f.link.absoluteString.replacingOccurrences(of: "https://raw.githubusercontent.com/", with: "https://media.githubusercontent.com/media/"))!)
            guard model, let e = await start(f.link) else { return f }
            d = e
        }
        return !model || d.range(of: Data("f_dc_0".utf8)) != nil ? f : nil
    }

    // MARK: fetching

    /// In the library folder on an external disk if there is one.
    var downloads: URL? { let all = Library.shared.folders; return (all.first { $0.path.hasPrefix("/Volumes/") } ?? all.first)?.appending(path: "GitHub") }
    func home(_ f: Remote) -> URL? {
        guard var u = downloads?.appending(path: "\(f.repo.owner)/\(f.repo.name)") else { return nil }
        if let r = f.release { u.append(path: r.replacingOccurrences(of: "/", with: "-").replacingOccurrences(of: "..", with: "-")) }
        return u.appending(path: f.path)
    }
    func kept(_ f: Remote) -> URL? { going[f.id] == nil ? home(f).flatMap { FileManager.default.fileExists(atPath: $0.path) ? $0 : nil } : nil }
    func newer(_ f: Remote) -> Bool { home(f).map { versions[$0.path] != nil && versions[$0.path] != f.version } ?? false }
    func stop(_ f: Remote) { fetches.removeValue(forKey: f.id)?.task?.cancel(); going[f.id] = nil }
    func fetch(_ f: Remote, open: Bool = false) {
        guard going[f.id] == nil else { return }
        troubles[f.id] = nil
        guard let to = home(f) else { troubles[f.id] = "Add a folder to the sidebar first, to keep downloads in"; return }
        let fm = FileManager.default, folder = to.deletingLastPathComponent()
        do { try fm.createDirectory(at: folder, withIntermediateDirectories: true) } catch { troubles[f.id] = "Connect the disk your splats are on"; return }
        if let room = try? folder.resourceValues(forKeys: [.volumeAvailableCapacityForImportantUsageKey, .volumeAvailableCapacityKey]), max(Int(room.volumeAvailableCapacityForImportantUsage ?? 0), room.volumeAvailableCapacity ?? 0) < f.size + 200_000_000 { troubles[f.id] = "There isn’t enough room on the disk"; return }
        going[f.id] = 0
        let part = folder.appending(path: ".\(to.lastPathComponent).part")
        let x = Fetch(size: f.size, to: part) { part in DispatchQueue.main.async { if self.going[f.id] != nil { self.going[f.id] = part } } } done: { wrong in
            let fm = FileManager.default
            var wrong = wrong
            if wrong == nil { do { if fm.fileExists(atPath: to.path) { _ = try fm.replaceItemAt(to, withItemAt: part) } else { try fm.moveItem(at: part, to: to) } } catch { wrong = "The download couldn’t be saved" } }
            try? fm.removeItem(at: part)
            DispatchQueue.main.async {
                guard self.fetches.removeValue(forKey: f.id) != nil else { return }
                self.going[f.id] = nil
                if let wrong { self.troubles[f.id] = wrong; return }
                self.versions[to.path] = f.version; UserDefaults.standard.set(self.versions, forKey: "fetched")
                Covers.shared.changed(to)
                Library.shared.look()
                if open, Library.shared.place == .repo(f.repo), Library.shared.path.isEmpty { Library.shared.open(to) }
            }
        }
        fetches[f.id] = x
        x.start(f.link)
    }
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

// MARK: views

struct AddRepository: View {
    @Environment(\.dismiss) private var dismiss
    @State private var text = ""
    @State private var problem: String?
    @State private var busy: Task<Void, Never>?
    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("Add GitHub Repository").font(.headline)
            Text("Paste a link to a public repository. Its splats appear in the library, and you choose which to download.").foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            TextField("Link", text: $text, prompt: Text("github.com/owner/repository")).labelsHidden().textFieldStyle(.roundedBorder).controlSize(.large).onSubmit(add).onChange(of: text) { problem = nil }
            Text(problem ?? " ").font(.callout).foregroundStyle(.red).fixedSize(horizontal: false, vertical: true)
            HStack {
                if busy != nil { ProgressView().controlSize(.small) }
                Spacer()
                Button("Cancel", role: .cancel) { busy?.cancel(); dismiss() }.keyboardShortcut(.cancelAction)
                Button("Add", action: add).keyboardShortcut(.defaultAction).disabled(busy != nil || text.isEmpty)
            }
        }
        .padding(20).frame(width: 420)
        .onAppear {
            // most often the link has just been copied
            if let s = NSPasteboard.general.string(forType: .string), s.count < 300, s.lowercased().contains("github.com/"), Repo(s) != nil { text = s.trimmingCharacters(in: .whitespacesAndNewlines) }
        }
    }
    private func add() {
        guard busy == nil else { return }
        guard let r = Repo(text) else { problem = "That isn’t a link to a GitHub repository."; return }
        busy = Task {
            do { try await GitHub.shared.add(r); dismiss() } catch is CancellationError {} catch { problem = error.localizedDescription }
            busy = nil
        }
    }
}

struct RepoShelf: View {
    let repo: Repo
    private let hub = GitHub.shared, library = Library.shared
    @State private var problem: String?
    @State private var busy = false
    @State private var search = ""
    private var all: [Remote]? { hub.lists[repo] }
    private var shown: [Remote] { (all ?? []).filter { search.isEmpty || $0.path.localizedStandardContains(search) } }

    var body: some View {
        ScrollView {
            LazyVGrid(columns: [GridItem(.adaptive(minimum: 260, maximum: 460), spacing: 24)], alignment: .leading, spacing: 28) {
                ForEach(shown) { f in
                    if let u = hub.kept(f), let s = Library.splat(u) {
                        SplatTile(splat: s, chosen: library.selected == u, note: hub.newer(f) ? "Newer version on GitHub" : nil)
                            .contextMenu {
                                Button("Open") { library.open(u) }
                                Button(hub.newer(f) ? "Download Newer Version" : "Download Again") { hub.fetch(f) }
                                Divider()
                                Button("Show in Finder") { NSWorkspace.shared.activateFileViewerSelecting([u]) }
                            }
                    } else { RemoteTile(file: f) }
                }
            }
            .padding(.horizontal, 24).padding(.top, 12).padding(.bottom, 32)
        }
        .overlay {
            if let all, all.isEmpty { ContentUnavailableView { Label("No Splats", systemImage: "folder") } description: { Text("This repository has no .splatscene, .ply, .spz or .splat files, or none that hold splats.") } }
            else if all != nil, shown.isEmpty { ContentUnavailableView.search(text: search) }
            else if all == nil, let problem { ContentUnavailableView { Label("The List Can’t Be Loaded", systemImage: "wifi.exclamationmark") } description: { Text(problem) } actions: { Button("Try Again") { Task { await look(true) } } } }
            else if all == nil { ProgressView() }
        }
        .navigationTitle(repo.name)
        .navigationSubtitle(all.map { $0.count == 1 ? "1 splat" : "\($0.count) splats" } ?? "")
        .toolbar { ToolbarItem { Button("Refresh", systemImage: "arrow.clockwise") { Task { await look(true) } }.disabled(busy).help("Check GitHub for new splats") } }
        .searchable(text: $search, prompt: "Search")
        .task(id: library.looks) { await look(false) }
        .alert("The list wasn’t refreshed", isPresented: Binding { all != nil && problem != nil } set: { if !$0 { problem = nil } }) {} message: { Text(problem ?? "") }
    }
    private func look(_ now: Bool) async {
        busy = true; defer { busy = false }
        do { try await hub.look(repo, now: now); problem = nil } catch is CancellationError {} catch { if now || all == nil { problem = error.localizedDescription } }
    }
}

private struct RemoteTile: View {
    let file: Remote
    private let hub = GitHub.shared
    private var going: Double? { hub.going[file.id] }
    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Button { if going == nil { hub.fetch(file, open: true) } else { hub.stop(file) } } label: {
                ZStack {
                    RoundedRectangle(cornerRadius: 14, style: .continuous).fill(.quinary)
                    if let going { ProgressView(value: going).progressViewStyle(.circular).overlay { Image(systemName: "stop.fill").font(.system(size: 9)).foregroundStyle(.secondary) } }
                    else { Image(systemName: "icloud.and.arrow.down").font(.system(size: 34, weight: .light)).foregroundStyle(.secondary) }
                }
                .aspectRatio(1.6, contentMode: .fit).contentShape(.rect)
            }
            .buttonStyle(.plain).help(going == nil ? "Download and open" : "Stop the download")
            .accessibilityLabel(going == nil ? "Download \(file.name)" : "Stop downloading \(file.name)")
            Caption(name: file.name, detail: detail)
        }
        .contextMenu { if going == nil { Button("Download") { hub.fetch(file) } } else { Button("Stop Download") { hub.stop(file) } }; Button("Show on GitHub") { NSWorkspace.shared.open(file.repo.page) } }
    }
    private var detail: String {
        if let t = hub.troubles[file.id] { return t }
        let size = file.size.formatted(.byteCount(style: .file))
        if let going { return "\(going.formatted(.percent.precision(.fractionLength(0)))) of \(size)" }
        return file.release.map { "\(size), release \($0)" } ?? size
    }
}
