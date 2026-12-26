import AppKit
import SwiftUI

/// The LUTs in the LUTs folder, and the one each splat is shown with.
@Observable final class Luts {
    static let shared = Luts()
    struct Group: Identifiable { let name: String, luts: [URL]; var id: String { name } }
    /// First the LUTs in the folder itself, then those in each folder inside it.
    private(set) var groups: [Group] = []
    private(set) var folder: URL?
    /// For the splat that is open.
    private(set) var chosen: URL?
    private(set) var strength = 1.0
    private(set) var trouble: String?
    @ObservationIgnored private let queue = DispatchQueue(label: "luts")
    @ObservationIgnored private var asked = 0

    private init() { find() }
    static func name(_ u: URL) -> String { u.deletingPathExtension().lastPathComponent }
    var all: [URL] { groups.flatMap(\.luts) }

    /// The folder chosen in Settings, else "LUTs" in the first folder of the library that can be written to, an external disk first.
    private func find() {
        if let p = UserDefaults.standard.string(forKey: "luts folder") { folder = URL(filePath: p, directoryHint: .isDirectory); return }
        let good = Library.shared.folders.filter { FileManager.default.isWritableFile(atPath: $0.path) }
        folder = (good.first { $0.path.hasPrefix("/Volumes/") } ?? good.first)?.appending(path: "LUTs", directoryHint: .isDirectory)
    }
    func look() async {
        find()
        guard let folder else { groups = []; return }
        let new = await Task.detached { () -> [Group] in
            let fm = FileManager.default
            func cubes(_ d: URL, deep: Bool) -> [URL] {
                guard let e = fm.enumerator(at: d, includingPropertiesForKeys: nil, options: deep ? [.skipsHiddenFiles, .skipsPackageDescendants] : [.skipsHiddenFiles, .skipsSubdirectoryDescendants]) else { return [] }
                return e.compactMap { $0 as? URL }.filter { $0.pathExtension.lowercased() == "cube" }.sorted { Self.name($0).localizedStandardCompare(Self.name($1)) == .orderedAscending }
            }
            let inside = ((try? fm.contentsOfDirectory(at: folder, includingPropertiesForKeys: [.isDirectoryKey], options: .skipsHiddenFiles)) ?? []).filter { (try? $0.resourceValues(forKeys: [.isDirectoryKey]).isDirectory) == true }
            return ([Group(name: "", luts: cubes(folder, deep: false))] + inside.map { Group(name: $0.lastPathComponent, luts: cubes($0, deep: true)) }.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }).filter { !$0.luts.isEmpty }
        }.value
        if new.flatMap(\.luts) != all { groups = new }
    }
    func askForFolder() {
        let p = NSOpenPanel()
        p.canChooseDirectories = true; p.canChooseFiles = false; p.canCreateDirectories = true; p.prompt = "Use"; p.directoryURL = folder
        guard p.runModal() == .OK, let u = p.url else { return }
        UserDefaults.standard.set(u.path, forKey: "luts folder")
        Task { await look() }
    }
    func showFolder() {
        guard let folder else { return askForFolder() }
        do { try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true); NSWorkspace.shared.open(folder) } catch { trouble = error.localizedDescription }
    }

    // MARK: the splat that is open

    private var kept: [String: [String: Any]] { get { UserDefaults.standard.dictionary(forKey: "luts") as? [String: [String: Any]] ?? [:] } set { UserDefaults.standard.set(newValue, forKey: "luts") } }
    private func keep() { if let f = Stage.shared.file { kept[f.path] = chosen.map { ["lut": $0.path, "strength": strength] } } }
    func renamed(_ from: URL, _ to: URL) { if let v = kept[from.path] { kept[from.path] = nil; kept[to.path] = v } }

    /// Puts back what the splat was last shown with.
    func opened(_ f: URL) {
        Task { await look() }
        let k = kept[f.path]
        strength = k?["strength"] as? Double ?? 1
        use((k?["lut"] as? String).map { URL(filePath: $0) })
    }
    func choose(_ u: URL?) { if chosen == nil { strength = 1 }; use(u); keep() }
    func setStrength(_ v: Double) { strength = v; Stage.shared.lutStrength(v); keep() }
    func next() {
        guard !all.isEmpty else { return }
        let i = chosen.flatMap { all.firstIndex(of: $0) }.map { $0 + 1 } ?? 0
        choose(i < all.count ? all[i] : nil)
    }
    private func use(_ u: URL?) {
        chosen = u; trouble = nil; asked += 1
        let no = asked
        Stage.shared.lutStrength(strength)
        // reading a big one takes a moment
        queue.async {
            let t = Stage.shared.lut(u)
            DispatchQueue.main.async { if no == self.asked { self.trouble = t } }
        }
    }
}

/// What the LUT menus hold, in the side panel and in the menu bar.
struct LutChoices: View {
    private let luts = Luts.shared
    private var chosen: Binding<URL?> { Binding { luts.chosen } set: { luts.choose($0) } }
    var body: some View {
        Picker("LUT", selection: chosen) { Text("None").tag(URL?.none); ForEach(luts.groups.first { $0.name.isEmpty }?.luts ?? [], id: \.self) { Text(Luts.name($0)).tag(URL?.some($0)) } }.pickerStyle(.inline).labelsHidden()
        ForEach(luts.groups.filter { !$0.name.isEmpty }) { g in
            Menu(g.name) { Picker(g.name, selection: chosen) { ForEach(g.luts, id: \.self) { Text(Luts.name($0)).tag(URL?.some($0)) } }.pickerStyle(.inline).labelsHidden() }
        }
    }
}

/// The part of the side panel under the file's details.
struct LutSection: View {
    @Bindable private var luts = Luts.shared
    var body: some View {
        Section {
            LabeledContent("LUT") {
                Menu(luts.chosen.map(Luts.name) ?? "None") {
                    LutChoices()
                }.fixedSize(horizontal: false, vertical: true).lineLimit(1).truncationMode(.middle)
            }
            VStack(spacing: 6) {
                LabeledContent("Strength") { Text(luts.strength.formatted(.percent.precision(.fractionLength(0)))).monospacedDigit() }
                Slider(value: Binding { luts.strength } set: { luts.setStrength($0) }, in: 0...1) { Text("Strength") }.labelsHidden()
            }.disabled(luts.chosen == nil)
            LabeledContent("LUTs Folder") { Button(luts.folder?.lastPathComponent ?? "Choose…") { luts.showFolder() }.buttonStyle(.link).help("Open the LUTs folder in Finder") }
        } footer: {
            if let t = luts.trouble { Text(t).foregroundStyle(.red) }
            else if luts.all.isEmpty { Text("Put .cube files in this folder to use them here.").foregroundStyle(.secondary) }
        }
        .task(id: Library.shared.looks) { await luts.look() }
    }
}
