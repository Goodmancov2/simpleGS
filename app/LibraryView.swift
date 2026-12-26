import SwiftUI

struct MainView: View {
    @Bindable private var library = Library.shared
    @Bindable private var hub = GitHub.shared
    @Bindable private var updates = Updates.shared
    @Bindable private var maker = Maker.shared
    @State private var columns = NavigationSplitViewVisibility.automatic
    @State private var before = NavigationSplitViewVisibility.all
    @State private var startedInSplat = true // until it is known
    @State private var newName = ""
    @State private var problem: String?

    var body: some View {
        viewer
        .toolbar {
            ToolbarItem(placement: .principal) {
                Picker("Mode", selection: $maker.showing) { Text("Viewer").tag(false); Text("Creator").tag(true) }.pickerStyle(.segmented).labelsHidden().fixedSize()
            }
        }
        .onAppear {
            // macOS brings the window back as it was left, which may be with a splat open and the sidebar away
            DispatchQueue.main.async { startedInSplat = isSplat(library.path.last); columns = startedInSplat ? .detailOnly : .all }
        }
        .onChange(of: library.path) { old, new in
            // the sidebar makes room for a splat, and comes back as it was
            let (was, now) = (isSplat(old.last), isSplat(new.last))
            defer { startedInSplat = false }
            if now && !was { before = columns == .detailOnly && !startedInSplat ? .detailOnly : .all; columns = .detailOnly } else if was && !now { columns = before }
        }
        .dropDestination(for: URL.self) { urls, _ in
            let films = urls.filter(isVideo)
            if !films.isEmpty { maker.take(films); return true }
            let good = urls.filter { $0.hasDirectoryPath || kinds.contains($0.pathExtension.lowercased()) }
            good.forEach(library.take)
            return !good.isEmpty
        }
        // as in QuickTime, a picture is looked at in the dark
        .preferredColorScheme(isSplat(library.path.last) && !maker.showing ? .dark : nil)
        .sheet(isPresented: $library.showingHelp) { MovingAround() }
        .sheet(isPresented: $hub.adding) { AddRepository() }
        .sheet(isPresented: $updates.showing) { UpdateSheet() }
        .alert("Rename", isPresented: Binding { library.renaming != nil } set: { if !$0 { library.renaming = nil } }, presenting: library.renaming) { s in
            TextField("Name", text: $newName)
            Button("Rename") { problem = library.rename(s, to: newName) }
            Button("Cancel", role: .cancel) {}
        }
        .onChange(of: library.renaming) { _, s in if let s { newName = s.name } }
        .alert("The splat wasn’t renamed", isPresented: Binding { problem != nil } set: { if !$0 { problem = nil } }) {} message: { Text(problem ?? "") }
    }
    private var viewer: some View {
        NavigationSplitView(columnVisibility: $columns) {
            Sidebar().navigationSplitViewColumnWidth(min: 180, ideal: 210, max: 320)
        } detail: {
            if maker.showing { Creator() } else { shelves }
        }
    }
    private var shelves: some View {
        NavigationStack(path: $library.path) {
            Group {
                switch library.place {
                case .folder(let f)?: Shelf(place: .folder(f)).id(f)
                case .repo(let r)?: RepoShelf(repo: r).id(r)
                default: Shelf(place: .recent)
                }
            }
            .settingsInCorner()
            .navigationDestination(for: Step.self) { step in
                switch step {
                case .folder(let f): Shelf(place: .folder(f)).settingsInCorner()
                case .splat(let f): StageView(file: f)
                }
            }
        }
    }
    private func isSplat(_ s: Step?) -> Bool { if case .splat? = s { true } else { false } }
}

private struct Sidebar: View {
    @Bindable private var library = Library.shared
    private let hub = GitHub.shared, maker = Maker.shared
    var body: some View {
        // in the creator nothing is chosen, and a click leads back to the viewer
        List(selection: Binding { maker.showing ? nil : library.place } set: { if let p = $0 { library.place = p; maker.showing = false } }) {
            Label("Recents", systemImage: "clock").tag(Place.recent)
            Section("Folders") {
                ForEach(library.folders, id: \.self) { f in
                    Label(f.lastPathComponent, systemImage: "folder").tag(Place.folder(f))
                        .contextMenu {
                            Button("Show in Finder") { NSWorkspace.shared.activateFileViewerSelecting([f]) }
                            Button("Remove from Sidebar") { library.remove(f) }
                        }
                }
                .onMove(perform: library.move)
            }
            if !hub.repos.isEmpty {
                Section("GitHub") {
                    ForEach(hub.repos) { r in
                        Label(r.name, systemImage: "cloud").tag(Place.repo(r)).help("\(r.owner)/\(r.name)")
                            .contextMenu {
                                Button("Show on GitHub") { NSWorkspace.shared.open(r.page) }
                                Button("Remove from Sidebar") { hub.remove(r) }
                            }
                    }
                    .onMove(perform: hub.move)
                }
            }
        }
        .safeAreaInset(edge: .bottom) {
            VStack(spacing: 0) {
            if !maker.showing { MakingRow() }
            Menu {
                Button("New Splat from Video…", systemImage: "video.badge.plus") { Maker.shared.take() }
                Divider()
                Button("Folder…", systemImage: "folder") { library.askForFolder() }
                Button("GitHub Repository…", systemImage: "cloud") { hub.adding = true }
            } label: { Label("Add", systemImage: "plus") }
                .menuStyle(.button).buttonStyle(.borderless).menuIndicator(.hidden).fixedSize().frame(maxWidth: .infinity, alignment: .leading).padding(.horizontal, 18).padding(.vertical, 14)
            }
        }
    }
}

/// The splats in one place.
private struct Shelf: View {
    let place: Place
    private let library = Library.shared
    @AppStorage("order") private var order = Order.name
    @State private var folders: [Folder] = []
    @State private var splats: [Splat]?
    @State private var missing = false
    @State private var search = ""
    @State private var across = 1
    @FocusState private var focused: Bool

    private var shown: [Splat] {
        let s = (splats ?? []).filter { search.isEmpty || $0.name.localizedStandardContains(search) }
        if place == .recent { return s }
        return switch order {
        case .name: s.sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
        case .date: s.sorted { $0.date > $1.date }
        case .size: s.sorted { $0.size > $1.size }
        }
    }
    private var shownFolders: [Folder] { folders.filter { search.isEmpty || $0.name.localizedStandardContains(search) } }
    private var title: String { if case .folder(let f) = place { f.lastPathComponent } else { "Recents" } }

    var body: some View {
        ScrollViewReader { scroll in
            ScrollView {
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 260, maximum: 460), spacing: 24)], alignment: .leading, spacing: 28) {
                    ForEach(shownFolders) { FolderTile(folder: $0) }
                    ForEach(shown) { SplatTile(splat: $0, chosen: library.selected == $0.url).id($0.url) }
                }
                .padding(.horizontal, 24).padding(.top, 12).padding(.bottom, 32)
                .onGeometryChange(for: Int.self) { max(1, Int(($0.size.width - 48 + 24) / 284)) } action: { across = $0 }
            }
            .background { Color.clear.contentShape(.rect).onTapGesture { library.selected = nil; focused = true } }
            .focusable().focusEffectDisabled().focused($focused)
            .onMoveCommand { d in
                let s = shown.map(\.url)
                guard !s.isEmpty else { return }
                guard let i = library.selected.flatMap({ s.firstIndex(of: $0) }) else { library.selected = s[0]; return }
                let j = switch d { case .left: i - 1; case .right: i + 1; case .up: i - across; case .down: i + across; @unknown default: i }
                if s.indices.contains(j) { library.selected = s[j]; scroll.scrollTo(s[j]) }
            }
            .onKeyPress(.return) { guard let f = library.selected else { return .ignored }; library.open(f); return .handled }
        }
        .overlay { if let splats, splats.isEmpty, folders.isEmpty { empty } else if splats != nil, shown.isEmpty, shownFolders.isEmpty { ContentUnavailableView.search(text: search) } }
        .navigationTitle(title)
        .navigationSubtitle(splats.map { $0.isEmpty ? "" : $0.count == 1 ? "1 splat" : "\($0.count) splats" } ?? "")
        .toolbar {
            if place != .recent {
                ToolbarItem { Menu("Sort By", systemImage: "arrow.up.arrow.down") { Picker("Sort By", selection: $order) { ForEach(Order.allCases) { Text($0.rawValue).tag($0) } }.pickerStyle(.inline) } }
            }
        }
        .searchable(text: $search, prompt: "Search")
        .onAppear { focused = true }
        .task(id: library.looks) { await read() }
        .onChange(of: library.recent) { if place == .recent { Task { await read() } } }
    }
    @ViewBuilder private var empty: some View {
        if missing {
            ContentUnavailableView { Label("“\(title)” Isn’t Available", systemImage: "externaldrive.badge.xmark") } description: { Text("Connect the disk it’s on, or check that it hasn’t been moved.") }
        } else if place == .recent {
            ContentUnavailableView { Label("No Recent Splats", systemImage: "clock") } description: { Text("Splats you open appear here.") }
        } else {
            ContentUnavailableView { Label("No Splats", systemImage: "folder") } description: { Text("Splats you put in this folder appear here.") } actions: { Button("New Splat from Video…") { Maker.shared.take() }; if case .folder(let f) = place { Button("Show in Finder") { NSWorkspace.shared.open(f) } } }
        }
    }
    private func read() async {
        if case .folder(let f) = place {
            let r = await Library.read(folder: f)
            missing = r == nil; folders = r?.folders ?? []; splats = r?.splats ?? []
        } else { splats = await Library.read(library.recent) }
    }
}

private struct FolderTile: View {
    let folder: Folder
    var body: some View {
        Button { Library.shared.path.append(.folder(folder.url)) } label: {
            VStack(alignment: .leading, spacing: 8) {
                Image(nsImage: NSWorkspace.shared.icon(forFile: folder.url.path)).resizable().scaledToFit().padding(28)
                    .frame(maxWidth: .infinity).aspectRatio(1.6, contentMode: .fit)
                    .background(.quinary, in: .rect(cornerRadius: 14, style: .continuous))
                Caption(name: folder.name, detail: folder.count == 1 ? "1 splat" : "\(folder.count) splats")
            }
        }
        .buttonStyle(.plain)
    }
}

struct Caption: View {
    let name: String, detail: String
    var body: some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(name).font(.headline).lineLimit(1).truncationMode(.middle)
            Text(detail).font(.subheadline).foregroundStyle(.secondary).lineLimit(1)
        }
        .padding(.horizontal, 2)
    }
}

struct SplatTile: View {
    let splat: Splat, chosen: Bool
    var note: String?
    private var cover: Covers.Cover? { Covers.shared.all[splat.url] }
    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            Turning(splat: splat, cover: cover)
                .aspectRatio(1.6, contentMode: .fit)
                .clipShape(.rect(cornerRadius: 14, style: .continuous))
                .padding(4)
                .overlay { RoundedRectangle(cornerRadius: 18, style: .continuous).strokeBorder(.tint, lineWidth: chosen ? 3 : 0) }
                .padding(-4)
            Caption(name: splat.name, detail: detail)
        }
        .contentShape(.rect)
        .gesture(TapGesture(count: 2).onEnded { Library.shared.open(splat.url) })
        .simultaneousGesture(TapGesture().onEnded { Library.shared.selected = splat.url })
        .contextMenu {
            Button("Open") { Library.shared.open(splat.url) }
            Divider()
            Button("Rename…") { Library.shared.renaming = splat }
            Button("Show in Finder") { NSWorkspace.shared.activateFileViewerSelecting([splat.url]) }
        }
        .accessibilityElement(children: .combine)
        .accessibilityAddTraits(chosen ? [.isButton, .isSelected] : .isButton)
        .accessibilityAction { Library.shared.open(splat.url) }
        .task { Covers.shared.want(splat.url) }
    }
    private var detail: String {
        if let note { return note }
        if cover?.failed == true { return "This file can’t be read" }
        if let n = cover?.splats { return splatCount(n) }
        return " " // until it has been counted
    }
}

func splatCount(_ n: Int) -> String { n < 1_000_000 ? "\(n.formatted()) splats" : "\((Double(n) / 1e6).formatted(.number.precision(.fractionLength(1)))) million splats" }

/// A cover that goes round as the pointer moves across it, from where it stood, and goes back when the pointer leaves.
private struct Turning: View {
    let splat: Splat, cover: Covers.Cover?
    @Environment(\.accessibilityReduceMotion) private var still
    @State private var frames: [CGImage] = []
    @State private var angle = 0.0
    @State private var from: CGFloat?
    @State private var back: Task<Void, Never>?

    var body: some View {
        GeometryReader { g in
            ZStack {
                Rectangle().fill(.quinary)
                if let p = cover?.picture { Image(nsImage: p).resizable().scaledToFill() }
                else if cover?.failed == true { Image(systemName: "exclamationmark.triangle").font(.largeTitle).foregroundStyle(.tertiary) }
                else { ProgressView().controlSize(.small) }
                if !frames.isEmpty, step != 0 { Image(decorative: frames[step], scale: 1).resizable().interpolation(.high) }
            }
            .frame(width: g.size.width, height: g.size.height)
            .overlay {
                Pointer { x in
                    back?.cancel()
                    if from == nil { from = x - angle / Double(turns) * g.size.width; load() }
                    angle = (x - from!) / g.size.width * Double(turns)
                } left: { from = nil; settle() }
            }
        }
    }
    private var step: Int { let n = Int(angle.rounded()) % turns; return n < 0 ? n + turns : n }
    private func load() {
        guard frames.isEmpty, cover?.splats != nil else { return }
        Task { let f = await Covers.shared.turn(splat.url); if from != nil, f.count == turns { frames = f } }
    }
    private func settle() {
        back = Task {
            while !still, abs(angle) > 0.5 { angle *= 0.8; try? await Task.sleep(for: .milliseconds(16)); if Task.isCancelled { return } }
            angle = 0; frames = []
        }
    }
}

/// Tells where the pointer is while it moves over this place. Clicks go through.
private struct Pointer: NSViewRepresentable {
    let moved: (CGFloat) -> Void, left: () -> Void
    func makeNSView(context: Context) -> PointerView { PointerView() }
    func updateNSView(_ v: PointerView, context: Context) { v.moved = moved; v.left = left }
}
final class PointerView: NSView {
    var moved: (CGFloat) -> Void = { _ in }, left: () -> Void = {}
    override init(frame: NSRect) {
        super.init(frame: frame)
        addTrackingArea(NSTrackingArea(rect: .zero, options: [.mouseEnteredAndExited, .mouseMoved, .activeInKeyWindow, .inVisibleRect], owner: self))
    }
    required init?(coder: NSCoder) { fatalError() }
    override func hitTest(_ point: NSPoint) -> NSView? { nil }
    override func mouseEntered(with e: NSEvent) { mouseMoved(with: e) }
    override func mouseMoved(with e: NSEvent) { moved(convert(e.locationInWindow, from: nil).x) }
    override func mouseExited(with e: NSEvent) { left() }
}
