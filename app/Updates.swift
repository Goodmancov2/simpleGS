import AppKit
import CryptoKit
import SwiftUI

/// New versions of the app, from the releases of the repository named in Info.plist (UpdateRepository).
/// A release holds splat-viewer.zip with the app in it. release.sh makes one.
@MainActor @Observable final class Updates {
    static let shared = Updates()
    struct Version: Equatable { let number: String, notes: String, link: URL, size: Int, sum: String }
    enum State: Equatable { case idle, looking, current, found(Version), fetching(Version), failed(String) }
    private(set) var state = State.idle
    var showing = false
    static let here = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "0"
    static let repo = (Bundle.main.object(forInfoDictionaryKey: "UpdateRepository") as? String).flatMap { Repo($0) }
    private let session = URLSession(configuration: { let c = URLSessionConfiguration.ephemeral; c.httpAdditionalHeaders = ["User-Agent": "Splat Viewer"]; return c }())

    static func isNewer(_ a: String, than b: String) -> Bool { a.compare(b, options: .numeric) == .orderedDescending }

    /// Once a day by itself, and then only heard when there is something new.
    func lookQuietly() {
        let d = UserDefaults.standard
        guard Self.repo != nil, d.object(forKey: "look for updates") as? Bool ?? true, Date.now.timeIntervalSince1970 - d.double(forKey: "looked for updates") > 86_400 else { return }
        Task { if let v = try? await newest() { state = .found(v); showing = true }; d.set(Date.now.timeIntervalSince1970, forKey: "looked for updates") }
    }
    func look(sheet: Bool = true) {
        showing = sheet
        if case .fetching = state { return }
        state = .looking
        Task { do { state = try await newest().map(State.found) ?? .current } catch { state = .failed(error.localizedDescription) } }
    }
    private func newest() async throws -> Version? {
        struct Release: Decodable { struct File: Decodable { let name: String, size: Int, digest: String?, browser_download_url: URL }; let tag_name: String, body: String?, assets: [File] }
        guard let r = Self.repo else { throw Trouble("This copy of the app doesn’t know where its updates are.") }
        let (d, a): (Data, URLResponse)
        do { (d, a) = try await session.data(from: URL(string: "https://api.github.com/repos/\(r.owner)/\(r.name)/releases/latest")!) } catch { throw Trouble("GitHub can’t be reached. Check your internet connection.") }
        let code = (a as? HTTPURLResponse)?.statusCode ?? 0
        if code == 404 { throw Trouble("No version has been published on GitHub yet.") }
        guard code == 200, let l = try? JSONDecoder().decode(Release.self, from: d) else { throw Trouble("GitHub couldn’t answer just now. Try again later.") }
        let n = l.tag_name.hasPrefix("v") ? String(l.tag_name.dropFirst()) : l.tag_name
        guard Self.isNewer(n, than: Self.here) else { return nil }
        guard let f = l.assets.first(where: { $0.name == "splat-viewer.zip" }), let sum = f.digest, sum.hasPrefix("sha256:") else { throw Trouble("Version \(n) is out, but its download isn’t complete. Try again later.") }
        return Version(number: n, notes: l.body ?? "", link: f.browser_download_url, size: f.size, sum: String(sum.dropFirst(7)))
    }
    func install(_ v: Version) {
        if MainActor.assumeIsolated({ Maker.shared.busy || Tools.shared.installing != nil }) { state = .failed("A splat is being made. Update when it’s finished."); return }
        state = .fetching(v)
        Task {
            do { try await put(v) } catch { state = .failed(error.localizedDescription); return }
            // a small helper waits for this copy to end, then opens the new one
            let p = Process()
            p.executableURL = URL(filePath: "/bin/sh")
            p.arguments = ["-c", "while kill -0 \"$1\" 2>/dev/null; do sleep 0.2; done; /usr/bin/open \"$2\"", "sh", "\(ProcessInfo.processInfo.processIdentifier)", Bundle.main.bundleURL.path]
            do { try p.run() } catch { state = .failed("The new version is installed. Quit and open the app to use it."); return }
            // macOS does not let an app quit while a sheet is open, and closing one takes a moment
            showing = false
            for _ in 0..<30 where NSApp.windows.contains(where: { $0.attachedSheet != nil }) { try? await Task.sleep(for: .milliseconds(100)) }
            NSApp.terminate(nil)
            try? await Task.sleep(for: .seconds(2))
            exit(0) // the new version is in place and there is nothing to save
        }
    }
    /// Fetches the new app, makes sure it is what GitHub says and is this app, and only then puts it in this one's place.
    private func put(_ v: Version) async throws {
        let fm = FileManager.default, app = Bundle.main.bundleURL
        guard fm.isWritableFile(atPath: app.deletingLastPathComponent().path) else { throw Trouble("The app can’t replace itself here. Move it to your Applications folder first.") }
        let (d, a): (Data, URLResponse)
        do { (d, a) = try await session.data(from: v.link) } catch { throw Trouble("The download was interrupted. Nothing was changed.") }
        guard (a as? HTTPURLResponse)?.statusCode == 200 else { throw Trouble("GitHub couldn’t send the new version. Nothing was changed.") }
        guard SHA256.hash(data: d).map({ String(format: "%02x", $0) }).joined() == v.sum.lowercased() else { throw Trouble("The download was damaged. Nothing was changed.") }
        let room = try fm.url(for: .itemReplacementDirectory, in: .userDomainMask, appropriateFor: app, create: true)
        defer { try? fm.removeItem(at: room) }
        let zip = room.appending(path: "new.zip"), out = room.appending(path: "new")
        try d.write(to: zip)
        do { try await command("/usr/bin/ditto", ["-x", "-k", zip.path, out.path]) } catch { throw Trouble("The download couldn’t be unpacked. Nothing was changed.") }
        try await Task.detached {
            let new = out.appending(path: "Splat Viewer.app")
            var code: SecStaticCode?
            guard let b = Bundle(url: new), b.bundleIdentifier == Bundle.main.bundleIdentifier, b.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String == v.number,
                  SecStaticCodeCreateWithPath(new as CFURL, [], &code) == errSecSuccess, let code, SecStaticCodeCheckValidity(code, SecCSFlags(rawValue: kSecCSCheckAllArchitectures | kSecCSStrictValidate), nil) == errSecSuccess
            else { throw Trouble("The download isn’t a working copy of version \(v.number). Nothing was changed.") }
            do { _ = try fm.replaceItemAt(app, withItemAt: new) } catch { throw Trouble("The new version couldn’t be put in place. Nothing was changed.") }
        }.value
    }
}

struct UpdateSheet: View {
    private let updates = Updates.shared
    @Environment(\.dismiss) private var dismiss
    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            switch updates.state {
            case .idle, .looking: HStack(spacing: 10) { ProgressView().controlSize(.small); Text("Checking for updates…") }
            case .current:
                Text("Splat Viewer is up to date").font(.headline)
                Text("You have version \(Updates.here).").foregroundStyle(.secondary)
            case .found(let v), .fetching(let v):
                Text("Version \(v.number) is available").font(.headline)
                Text("You have version \(Updates.here). The download is \(v.size.formatted(.byteCount(style: .file))).").foregroundStyle(.secondary)
                if !v.notes.isEmpty { ScrollView { Text(v.notes).frame(maxWidth: .infinity, alignment: .leading).textSelection(.enabled) }.frame(maxHeight: 180).fixedSize(horizontal: false, vertical: true) }
            case .failed(let t):
                Text("The app wasn’t updated").font(.headline)
                Text(t).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            }
            HStack {
                if case .fetching = updates.state { ProgressView().controlSize(.small); Text("Updating…").foregroundStyle(.secondary) }
                Spacer()
                switch updates.state {
                case .found(let v):
                    Button("Later", role: .cancel) { dismiss() }.keyboardShortcut(.cancelAction)
                    Button("Update and Reopen") { updates.install(v) }.keyboardShortcut(.defaultAction)
                case .fetching: EmptyView()
                case .looking, .idle: Button("Cancel", role: .cancel) { dismiss() }.keyboardShortcut(.cancelAction)
                default: Button("Done") { dismiss() }.keyboardShortcut(.defaultAction)
                }
            }
            .padding(.top, 4)
        }
        .padding(20).frame(width: 400)
        .interactiveDismissDisabled({ if case .fetching = updates.state { true } else { false } }())
    }
}
