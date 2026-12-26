import AVFoundation
import SwiftUI
import UniformTypeIdentifiers

private let guide = URL(string: "https://github.com/Goodmancov2/simpleGS#make-a-splat-from-a-video")!
private let notebook = URL(string: "https://colab.research.google.com/github/Goodmancov2/simpleGS/blob/main/colab/simpleGS.ipynb")!
func isVideo(_ u: URL) -> Bool { UTType(filenameExtension: u.pathExtension)?.conforms(to: .movie) == true }
/// "About 12 minutes left"
func timeLeft(_ s: Int) -> String { s < 60 ? "Less than a minute left" : "About \(Duration.seconds((s + 30) / 60 * 60).formatted(.units(allowed: [.hours, .minutes], width: .wide))) left" }

/// Making a splat, from choosing the video to opening the result.
struct Creator: View {
    private let maker = Maker.shared
    var body: some View {
        Group { if maker.stage == .none { Choices() } else { Going() } }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .navigationTitle("Creator").toolbar(removing: .title)
            .overlay(alignment: .bottomTrailing) { SettingsButton() }
    }
}

private struct Choices: View {
    @Bindable private var maker = Maker.shared
    private let library = Library.shared
    @State private var pair = Paired.now
    @AppStorage("quality") private var quality = Maker.Quality.good
    @AppStorage("made on") private var place = Maker.Place.mac

    private var ready: Bool { !maker.videos.isEmpty && !clean.isEmpty && maker.folder != nil && (place == .other ? pair != nil : maker.tools) }
    private var clean: String { maker.name.trimmingCharacters(in: .whitespacesAndNewlines).replacingOccurrences(of: "/", with: "-").replacingOccurrences(of: ":", with: "-") }

    var body: some View {
        Form {
            Section {
                if maker.videos.isEmpty {
                    Button(action: choose) {
                        VStack(spacing: 6) {
                            Image(systemName: "video.badge.plus").font(.system(size: 30, weight: .light)).foregroundStyle(.secondary)
                            Text("Choose a video, or drop one here").fontWeight(.medium)
                            Text("Walk slowly all the way round, and keep what you’re filming in view.").font(.callout).foregroundStyle(.secondary)
                        }
                        .frame(maxWidth: .infinity).padding(.vertical, 18).contentShape(.rect)
                    }.buttonStyle(.plain)
                } else {
                    ForEach(maker.videos, id: \.self) { v in VideoRow(video: v) { maker.videos.removeAll { $0 == v } } }
                    Button("Add Another Video…", action: choose)
                }
            }
            Section {
                TextField("Name", text: $maker.name, prompt: Text("Name"))
                Picker("Save In", selection: $maker.folder) { ForEach(library.folders, id: \.self) { Text($0.lastPathComponent).tag(URL?.some($0)) } }
                Picker("Quality", selection: $quality) { ForEach(Maker.Quality.allCases) { Text($0.name).tag($0) } }.pickerStyle(.segmented)
                Text(about).font(.callout).foregroundStyle(.secondary)
            }
            Section {
                Picker("Make It On", selection: $place) { ForEach(Maker.Place.allCases) { Text($0.rawValue).tag($0) } }
                switch place {
                case .mac: ToolsRow(why: "Uses COLMAP and Brush, two free programs.")
                case .other: PairRow(pair: $pair)
                case .colab:
                    Text("Google’s computers do the training, with your own Google account. This Mac works out where the camera was, then packs one file for you to upload.").font(.callout).foregroundStyle(.secondary)
                    ToolsRow(why: "Uses COLMAP on this Mac.")
                }
            }
        }
        .formStyle(.grouped).scrollContentBackground(.hidden).frame(maxWidth: 560)
        .safeAreaInset(edge: .bottom) {
            Button { maker.start(Maker.Job(name: clean, videos: maker.videos, quality: quality, place: place, folder: maker.folder!)); maker.videos = []; maker.name = "" } label: { Text("Make Splat").frame(minWidth: 140) }
                .buttonStyle(.glassProminent).controlSize(.large).disabled(!ready).padding(.vertical, 16)
        }
        .onAppear {
            maker.look()
            if maker.folder.map(library.folders.contains) != true { if case .folder(let f)? = library.place, library.folders.contains(f) { maker.folder = f } else { maker.folder = library.folders.first } }
        }
    }
    private var about: String {
        switch quality {
        case .quick: "A first look, to see if the video works."
        case .good: "Sharp, and the one to use most of the time. Takes about three times as long as Quick."
        case .best: "The most detail. Best left to a computer with an NVIDIA card, or overnight."
        }
    }
    private func choose() {
        let p = NSOpenPanel()
        p.allowedContentTypes = [.movie]; p.allowsMultipleSelection = true; p.prompt = "Choose"
        if p.runModal() == .OK { maker.take(p.urls) }
    }
}

private struct VideoRow: View {
    let video: URL, remove: () -> Void
    @State private var picture: NSImage?
    @State private var seconds: Double?
    var body: some View {
        HStack(spacing: 10) {
            ZStack { Rectangle().fill(.quinary); if let picture { Image(nsImage: picture).resizable().scaledToFill() } }.frame(width: 64, height: 40).clipShape(.rect(cornerRadius: 6, style: .continuous))
            VStack(alignment: .leading, spacing: 2) {
                Text(video.lastPathComponent).lineLimit(1).truncationMode(.middle)
                Text(seconds.map { Duration.seconds($0).formatted(.time(pattern: .minuteSecond)) } ?? " ").font(.subheadline).foregroundStyle(.secondary).monospacedDigit()
            }
            Spacer()
            Button("Remove", systemImage: "minus.circle", action: remove).labelStyle(.iconOnly).buttonStyle(.borderless).help("Don’t use this video")
        }
        .task {
            let a = AVURLAsset(url: video), g = AVAssetImageGenerator(asset: a)
            seconds = try? await a.load(.duration).seconds
            g.appliesPreferredTrackTransform = true; g.maximumSize = CGSize(width: 200, height: 200)
            if let i = try? await g.image(at: CMTime(seconds: min(1, (seconds ?? 0) / 2), preferredTimescale: 600)).image { picture = NSImage(cgImage: i, size: .zero) }
        }
    }
}

/// Whether the tools are on this Mac, and a button that puts them there.
struct ToolsRow: View {
    let why: String
    private let maker = Maker.shared
    var body: some View {
        if let i = maker.installing {
            VStack(alignment: .leading, spacing: 6) {
                HStack { Text(i.say).foregroundStyle(.secondary); Spacer(); Button("Stop") { maker.stopInstalling() } }
                ProgressView(value: i.part)
            }
        } else {
            LabeledContent {
                if maker.tools { Image(systemName: "checkmark.circle.fill").foregroundStyle(.green).accessibilityLabel("Installed") } else { Button("Install") { maker.install() } }
            } label: {
                Text(maker.tools ? "Ready on this Mac" : "Not set up on this Mac yet")
                Text(maker.tools ? why : "\(why) Downloads about 200 MB into \(maker.home.deletingLastPathComponent().path(percentEncoded: false)).")
                if let t = maker.installTrouble { Text(t).foregroundStyle(.red) }
            }
        }
    }
}

/// The computer that is paired, or the fields to pair one.
struct PairRow: View {
    @Binding var pair: Paired?
    @State private var address = ""
    @State private var code = ""
    @State private var problem: String?
    @State private var busy = false
    var body: some View {
        if let pair {
            LabeledContent { Button("Forget") { Paired.forget(); self.pair = nil } } label: { Text(pair.name); Text(pair.card.isEmpty ? pair.address : "\(pair.card), \(pair.address)") }
        } else {
            LabeledContent { Link("Set It Up", destination: guide) } label: { Text("Run Splat Helper on the other computer"); Text("It works on Windows and Mac, and shows the address and code to enter here.") }
            TextField("Address", text: $address, prompt: Text("192.168.1.20:8771")).onSubmit(go)
            TextField("Code", text: $code, prompt: Text("ABCD-EFGH-JKMN")).onSubmit(go)
            HStack { if let problem { Text(problem).font(.callout).foregroundStyle(.red) }; Spacer(); if busy { ProgressView().controlSize(.small) }; Button("Connect", action: go).disabled(busy || address.isEmpty || code.isEmpty) }
        }
    }
    private func go() {
        guard !busy else { return }
        busy = true; problem = nil
        Task { do { pair = try await Paired.pair(address: address, code: code) } catch { problem = error.localizedDescription }; busy = false }
    }
}

/// How it is going, and what to do when it has ended.
private struct Going: View {
    private let maker = Maker.shared
    var body: some View {
        VStack(alignment: .leading, spacing: 14) {
            switch maker.stage {
            case .none: EmptyView()
            case .working:
                Text("Making “\(maker.job?.name ?? "")”").font(.headline)
                ProgressView(value: maker.part)
                HStack(alignment: .firstTextBaseline) { Text(maker.say); Spacer(); Text(maker.left.map(timeLeft) ?? " ") }.font(.callout).foregroundStyle(.secondary)
                Text(maker.job?.place == .other ? "You can go back to Viewer meanwhile. The other computer does the work, but leave Splat Viewer open to collect the splat." : "You can go back to Viewer meanwhile. Leave Splat Viewer open until it’s finished.").font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                buttons { Button("Stop", role: .destructive) { maker.cancel() } } last: { EmptyView() }
            case .failed(let t):
                Text("“\(maker.job?.name ?? "")” isn’t finished").font(.headline)
                Text(t).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                buttons { Button("Discard", role: .destructive) { maker.forget() } } last: { Button("Try Again") { maker.again() }.keyboardShortcut(.defaultAction) }
            case .done(let f):
                Text("“\(f.deletingPathExtension().lastPathComponent)” is ready").font(.headline)
                Text("It’s in \(f.deletingLastPathComponent().lastPathComponent).").foregroundStyle(.secondary)
                buttons { EmptyView() } last: { Button("Make Another") { maker.forget() }.keyboardShortcut(.cancelAction); Button("Open") { maker.forget(); Library.shared.open(f) }.keyboardShortcut(.defaultAction) }
            case .colab(let f):
                Text("Ready for Google Colab").font(.headline)
                Grid(alignment: .leadingFirstTextBaseline, horizontalSpacing: 10, verticalSpacing: 12) {
                    step(1, "Open the notebook, then choose Runtime > Run all.") { Button("Open Notebook") { NSWorkspace.shared.open(notebook) } }
                    step(2, "When it asks for a file, give it “\(f.lastPathComponent)”.") { Button("Show File") { NSWorkspace.shared.activateFileViewerSelecting([f]) } }
                    step(3, "When it’s finished, the splat downloads by itself. Add it to your library.") { Button("Add Splat…") { add(to: f.deletingLastPathComponent()) } }
                }
                buttons { EmptyView() } last: { Button("Finished") { maker.forget() } }
            }
        }
        .padding(24).frame(width: 480).background(.quinary, in: .rect(cornerRadius: 20, style: .continuous))
    }
    private func step(_ n: Int, _ text: String, @ViewBuilder button: () -> some View) -> some View {
        GridRow { Text("\(n).").monospacedDigit().foregroundStyle(.secondary); Text(text).fixedSize(horizontal: false, vertical: true).frame(maxWidth: .infinity, alignment: .leading); button().gridColumnAlignment(.trailing) }
    }
    private func buttons(@ViewBuilder first: () -> some View, @ViewBuilder last: () -> some View) -> some View { HStack { first(); Spacer(); last() }.padding(.top, 4) }
    private func add(to folder: URL) {
        let p = NSOpenPanel()
        p.allowedContentTypes = kinds.compactMap { UTType(filenameExtension: $0) }; p.prompt = "Add"
        p.directoryURL = FileManager.default.urls(for: .downloadsDirectory, in: .userDomainMask).first
        guard p.runModal() == .OK, let u = p.url else { return }
        let to = Maker.free(folder, u.deletingPathExtension().lastPathComponent, u.pathExtension)
        do { try FileManager.default.copyItem(at: u, to: to) } catch { NSAlert(error: error).runModal(); return }
        maker.forget(); Library.shared.open(to)
    }
}

/// In the sidebar while one is being made, or waits to be looked at.
struct MakingRow: View {
    private let maker = Maker.shared
    var body: some View {
        if maker.stage != .none {
            Button { maker.showing = true } label: {
                VStack(alignment: .leading, spacing: 5) {
                    Text(maker.job?.name ?? "").fontWeight(.medium).lineLimit(1).truncationMode(.middle)
                    if maker.busy { ProgressView(value: maker.part).controlSize(.small) }
                    Text(line).font(.caption).foregroundStyle(.secondary).lineLimit(1)
                }
                .padding(12).frame(maxWidth: .infinity, alignment: .leading).background(.quinary, in: .rect(cornerRadius: 12, style: .continuous)).contentShape(.rect)
            }
            .buttonStyle(.plain).padding(.horizontal, 10)
        }
    }
    private var line: String {
        switch maker.stage {
        case .none: ""
        case .working: maker.left.map(timeLeft) ?? maker.say
        case .failed: "Not finished. Click to see why."
        case .done: "Ready to open"
        case .colab: "Ready for Google Colab"
        }
    }
}
