import AppKit
import SwiftUI

HelperApp.main()

/// Splat Helper: makes splats on this Mac for Splat Viewer on another one, and shows how they are going.
struct HelperApp: App {
    @NSApplicationDelegateAdaptor(Delegate.self) private var delegate
    var body: some Scene {
        Window("Splat Helper", id: "main") { HelperView().frame(minWidth: 460, minHeight: 420) }
            .defaultSize(width: 540, height: 680)
            .commands {
                CommandGroup(after: .appInfo) { Button("Remove Splat Helper…") { askToRemove() } }
                CommandGroup(replacing: .newItem) {}
                CommandGroup(replacing: .help) { Link("How to Use Splat Helper", destination: guide) }
            }
    }
}
let guide = URL(string: "https://github.com/Goodmancov2/simpleGS#another-computer")!

final class Delegate: NSObject, NSApplicationDelegate {
    func applicationDidFinishLaunching(_ notification: Notification) { Helper.shared.start() }
    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { true }
    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        guard let s = Helper.shared.working else { return .terminateNow }
        let a = NSAlert()
        a.messageText = "“\(s.name)” isn’t finished"
        a.informativeText = "If you quit now, it goes on the next time you open Splat Helper."
        a.addButton(withTitle: "Keep Making It"); a.addButton(withTitle: "Quit")
        return a.runModal() == .alertFirstButtonReturn ? .terminateCancel : .terminateNow
    }
    func applicationWillTerminate(_ notification: Notification) { Helper.shared.stop() }
}

@MainActor func askToRemove() {
    let a = NSAlert()
    a.messageText = "Remove Splat Helper from this Mac?"
    a.informativeText = "This deletes the tools it downloaded and any splat that hasn’t been collected yet, and moves the app to the Trash. Splats in Splat Viewer are kept."
    a.addButton(withTitle: "Remove").hasDestructiveAction = true; a.addButton(withTitle: "Cancel")
    if a.runModal() == .alertFirstButtonReturn { Helper.shared.remove() }
}

struct HelperView: View {
    private let helper = Helper.shared, tools = Tools.shared
    var body: some View { page.onChange(of: tools.ready) { if tools.ready { helper.start() } } }
    @ViewBuilder private var page: some View {
        if !tools.ready { SetUp() } else if let said = helper.said { Running(said: said) } else if let t = helper.trouble {
            ContentUnavailableView { Label("Splat Helper isn’t running", systemImage: "exclamationmark.triangle") } description: { Text(t) } actions: { Button("Try Again") { helper.start() } }
        } else { ProgressView("Starting…") }
    }
}

/// The first time: where the tools go, and the button that puts them there.
private struct SetUp: View {
    private let helper = Helper.shared, tools = Tools.shared
    @State private var folder = Helper.shared.folder
    var body: some View {
        VStack(spacing: 18) {
            Image(nsImage: NSApp.applicationIconImage).resizable().frame(width: 96, height: 96)
            VStack(spacing: 6) {
                Text("Make splats on this Mac").font(.title2.weight(.semibold))
                Text("Splat Viewer on another Mac sends the photos here. This Mac does the work, and sends the splat back.").multilineTextAlignment(.center).foregroundStyle(.secondary)
            }.frame(maxWidth: 360)
            Form {
                LabeledContent { Button("Change…", action: choose).disabled(tools.installing != nil) } label: { Text("Keep the tools in"); Text(folder.path(percentEncoded: false)).textSelection(.enabled) }
            }.formStyle(.grouped).scrollDisabled(true).scrollContentBackground(.hidden).frame(maxWidth: 480).fixedSize(horizontal: false, vertical: true)
            if let i = tools.installing {
                VStack(spacing: 8) { ProgressView(value: i.part); HStack { Text(i.say).foregroundStyle(.secondary); Spacer(); Button("Stop") { tools.stop() } } }.frame(maxWidth: 440)
            } else {
                if let t = tools.trouble { Text(t).foregroundStyle(.red).multilineTextAlignment(.center).frame(maxWidth: 440) }
                Button { tools.install() } label: { Text("Install").frame(minWidth: 120) }.buttonStyle(.glassProminent).controlSize(.large).keyboardShortcut(.defaultAction)
                Text("Downloads COLMAP, Brush and Python, about 200 MB, and needs 3 GB of room.").font(.callout).foregroundStyle(.secondary)
            }
        }
        .padding(24).frame(maxWidth: .infinity, maxHeight: .infinity)
    }
    private func choose() {
        let p = NSOpenPanel()
        p.canChooseDirectories = true; p.canChooseFiles = false; p.canCreateDirectories = true; p.prompt = "Choose"; p.message = "Choose where Splat Helper keeps its tools. It makes its own folder there."
        guard p.runModal() == .OK, let u = p.url else { return }
        folder = u.lastPathComponent == "Splat Helper" ? u : u.appending(path: "Splat Helper", directoryHint: .isDirectory); helper.folder = folder
    }
}

private struct Running: View {
    let said: Said
    private let helper = Helper.shared
    @State private var copied = false
    var body: some View {
        Form {
            Section {
                LabeledContent("Address") { Text(said.address.isEmpty ? "No network" : said.address).font(.title3.monospaced()).textSelection(.enabled) }
                LabeledContent("Code") { Text(said.code).font(.title3.monospaced()).textSelection(.enabled) }
            } header: { Text("Connect") } footer: {
                HStack(alignment: .firstTextBaseline) {
                    Text("In Splat Viewer, open Creator, choose Another Computer, and enter these.").foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
                    Spacer()
                    Button("New Code") { helper.newCode() }.buttonStyle(.link).help("Macs that were connected with the old code have to connect again.")
                }.frame(maxWidth: .infinity)
            }
            Section("Now") {
                if said.jobs.isEmpty { Text("Nothing to do yet. Splats appear here as soon as Splat Viewer sends one.").foregroundStyle(.secondary) }
                ForEach(said.jobs) { SplatRow(splat: $0) }
            }
            if !said.past.isEmpty {
                Section {
                    ForEach(Array(said.past.enumerated()), id: \.offset) { _, p in
                        LabeledContent { Text(p.ended.map { Date(timeIntervalSince1970: $0).formatted(date: .abbreviated, time: .shortened) } ?? "") } label: { Text(p.name); Text(facts(p.quality, p.photos, p.splats, p.size, p.took)) }
                    }
                } header: { HStack { Text("Collected"); Spacer(); Button("Clear") { helper.clear() }.buttonStyle(.link).font(.callout) } }
            }
        }
        .formStyle(.grouped)
    }
}

private func facts(_ quality: String, _ photos: Int?, _ splats: Int?, _ size: Int?, _ took: Int?) -> String {
    [quality.capitalized, photos.map { "\($0) photos" }, splats.map { "\($0.formatted()) splats" }, size.map { $0.formatted(.byteCount(style: .file)) },
     took.map { "took \(Duration.seconds($0).formatted(.units(allowed: [.hours, .minutes, .seconds], width: .abbreviated, maximumUnitCount: 2)))" }].compactMap { $0 }.joined(separator: ", ")
}

/// One splat: its first photo, how far it is, and what is known about it.
private struct SplatRow: View {
    let splat: Said.Splat
    @State private var picture: NSImage?
    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 12) {
                ZStack { Rectangle().fill(.quinary); if let picture { Image(nsImage: picture).resizable().scaledToFill() } }.frame(width: 96, height: 60).clipShape(.rect(cornerRadius: 8, style: .continuous))
                VStack(alignment: .leading, spacing: 3) {
                    Text(splat.name).font(.headline).lineLimit(1).truncationMode(.middle)
                    Text(line).foregroundStyle(splat.state == "failed" ? AnyShapeStyle(.red) : AnyShapeStyle(.secondary)).fixedSize(horizontal: false, vertical: true)
                }
                Spacer()
                Button(splat.state == "working" ? "Stop" : "Remove") { Helper.shared.drop(splat.id) }
            }
            if splat.state == "working" {
                ProgressView(value: splat.part)
                HStack { Text("\(Int(splat.part * 100))%"); Spacer(); Text(splat.left.map(timeLeft) ?? " ") }.font(.callout).foregroundStyle(.secondary).monospacedDigit()
                Grid(alignment: .leading, horizontalSpacing: 28, verticalSpacing: 4) {
                    GridRow { ForEach(details, id: \.0) { Text($0.0).font(.caption).foregroundStyle(.secondary) } }
                    GridRow { ForEach(details, id: \.0) { Text($0.1).monospacedDigit() } }
                }
            }
        }
        .padding(.vertical, 4)
        .task(id: splat.photos == nil) { if let i = NSImage(contentsOfFile: splat.photo) { picture = i } }
    }
    private var line: String {
        switch splat.state {
        case "done": "Waiting for Splat Viewer to collect it. " + facts(splat.quality, nil, splat.splats, splat.size, splat.took)
        case "photos": "Receiving photos: \(splat.photos ?? 0) so far"
        default: splat.say
        }
    }
    private var details: [(String, String)] {
        var d = [("Quality", splat.quality.capitalized)]
        if let n = splat.photos { d.append(("Photos", splat.placed.map { "\($0) of \(n) used" } ?? "\(n)")) }
        if let s = splat.step, let n = splat.steps { d.append(("Step", "\(s.formatted()) of \(n.formatted())")) }
        if let n = splat.splats { d.append(("Splats", n.formatted())) }
        return d
    }
}
