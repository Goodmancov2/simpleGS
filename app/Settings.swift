import SwiftUI

/// The round button in the bottom right corner.
struct SettingsButton: View {
    var body: some View {
        SettingsLink { Label("Settings", systemImage: "gearshape").labelStyle(.iconOnly).font(.title3) }
            .buttonStyle(.glass).buttonBorderShape(.circle).controlSize(.extraLarge).help("Settings").padding(16)
    }
}
extension View {
    /// Over a list that scrolls: its last row can be moved clear of the button.
    func settingsInCorner() -> some View { contentMargins(.bottom, 72, for: .scrollContent).overlay(alignment: .bottomTrailing) { SettingsButton() } }
}

struct SettingsView: View {
    private let updates = Updates.shared, hub = GitHub.shared, luts = Luts.shared, maker = Maker.shared, tools = Tools.shared
    @AppStorage("look for updates") private var byItself = true
    @State private var chosen: Repo.ID?
    @State private var adding = false

    var body: some View {
        Form {
            Section("Updates") {
                Toggle("Check for updates once a day", isOn: $byItself)
                LabeledContent {
                    switch updates.state {
                    case .looking, .fetching: ProgressView().controlSize(.small)
                    case .found(let v): Button("Update and Reopen") { updates.install(v) }
                    default: Button("Check Now") { updates.look(sheet: false) }
                    }
                } label: { Text("Version \(Updates.here)"); Text(status) }
                if let r = Updates.repo { LabeledContent("Updates come from") { Link("\(r.owner)/\(r.name)", destination: r.page) } }
            }
            Section {
                ForEach(hub.repos) { r in
                    LabeledContent {
                        Button("Remove", systemImage: "minus.circle") { hub.remove(r) }.labelStyle(.iconOnly).buttonStyle(.borderless).help("Remove from the sidebar. Downloaded splats are kept.")
                    } label: { Link("\(r.owner)/\(r.name)", destination: r.page) }
                }
                Button("Add Repository…") { adding = true }
            } header: { Text("GitHub Repositories") } footer: {
                Text(hub.downloads.map { "Downloaded splats are kept in \($0.path(percentEncoded: false))" } ?? "Add a folder to the sidebar to keep downloads in.").frame(maxWidth: .infinity, alignment: .leading).foregroundStyle(.secondary)
            }
            Section("Making Splats") {
                ToolsRow(why: "COLMAP, Brush and Python, in \(tools.home.path(percentEncoded: false))")
                if tools.ready { LabeledContent("Remove the tools") { Button("Remove") { tools.uninstall() }.disabled(maker.busy) } }
                LabeledContent { Link("Get It", destination: guide) } label: { Text("Splat Helper"); Text("An app for the other computer, Windows or Mac, that makes the splats there.") }
            }
            Section("LUTs") {
                LabeledContent {
                    Button("Choose…") { luts.askForFolder() }
                } label: { Text("LUTs Folder"); Text(luts.folder?.path(percentEncoded: false) ?? "Not chosen yet") }
            }
        }
        .formStyle(.grouped).frame(width: 480).fixedSize(horizontal: false, vertical: true)
        .sheet(isPresented: $adding) { AddRepository() }
    }
    private var status: String {
        switch updates.state {
        case .idle: "Not checked since the app was opened"
        case .looking: "Checking…"
        case .current: "Up to date"
        case .found(let v): "Version \(v.number) is available"
        case .fetching(let v): "Updating to version \(v.number)…"
        case .failed(let t): t
        }
    }
}
