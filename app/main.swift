import AppKit
import SwiftUI

// The app starts itself with --cover or --picture to draw without a window. The memory a big splat needs is given back
// when that copy ends.
let words = CommandLine.arguments
if words.count == 4, words[1] == "--cover" { makeCover(of: words[2], at: words[3]) }
if words.count == 6, words[1] == "--picture", let w = UInt32(words[3]), let h = UInt32(words[4]) { makePicture(of: words[5], at: words[2], w, h) }
SplatViewerApp.main()

struct SplatViewerApp: App {
    @NSApplicationDelegateAdaptor(Delegate.self) private var delegate
    @AppStorage("adjust") private var adjusting = false
    private let library = Library.shared, stage = Stage.shared

    var body: some Scene {
        Window("Splat Viewer", id: "main") { MainView().frame(minWidth: 640, minHeight: 420) }
            .defaultSize(width: 1280, height: 820)
            .windowToolbarStyle(.unified)
            .commands {
                CommandGroup(after: .appInfo) { Button("Check for Updates…") { Updates.shared.look() } }
                CommandGroup(replacing: .newItem) {
                    Button("New Splat from Video…") { Maker.shared.take() }.keyboardShortcut("n")
                    Button("Open…") { library.askForFile() }.keyboardShortcut("o")
                    Button("Add Folder…") { library.askForFolder() }.keyboardShortcut("o", modifiers: [.command, .shift])
                    Button("Add GitHub Repository…") { GitHub.shared.adding = true }
                }
                CommandGroup(replacing: .saveItem) {
                    Button("Close") { NSApp.keyWindow?.performClose(nil) }.keyboardShortcut("w")
                    Button("Save Picture…") { stage.savePicture() }.keyboardShortcut("s").disabled(!stage.ready)
                    Divider()
                    Button("Rename…") { library.askForName() }.disabled(stage.file != nil || library.selected == nil)
                    Button("Show in Finder") { if let f = stage.file ?? library.selected { NSWorkspace.shared.activateFileViewerSelecting([f]) } }
                        .keyboardShortcut("r", modifiers: [.command, .shift]).disabled(stage.file == nil && library.selected == nil)
                }
                CommandGroup(before: .toolbar) {
                    Button("Viewer") { Maker.shared.showing = false }.keyboardShortcut("1").disabled(!Maker.shared.showing)
                    Button("Creator") { Maker.shared.showing = true }.keyboardShortcut("2").disabled(Maker.shared.showing)
                    Divider()
                    Button("Reset View") { stage.goHome() }.keyboardShortcut("r").disabled(!stage.ready || stage.state.home)
                    Button("Use as Opening View") { stage.keepView() }.disabled(!stage.ready || stage.state.home)
                    Button("Turn Upright") { stage.nextUp() }.disabled(!stage.ready)
                    Menu("LUT") { LutChoices(); Divider(); Button("Open LUTs Folder") { Luts.shared.showFolder() } }.disabled(!stage.ready)
                    Divider()
                    Button(adjusting ? "Hide Adjustments" : "Show Adjustments") { adjusting.toggle() }.keyboardShortcut("i").disabled(stage.file == nil)
                    Divider()
                }
                SidebarCommands()
                CommandGroup(replacing: .help) { Button("Moving Around") { library.showingHelp = true } }
            }
        Settings { SettingsView() }
    }
}

final class Delegate: NSObject, NSApplicationDelegate {
    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { true }
    func applicationShouldTerminate(_ sender: NSApplication) -> NSApplication.TerminateReply {
        guard Maker.shared.busy else { return .terminateNow }
        let a = NSAlert()
        a.messageText = "“\(Maker.shared.job?.name ?? "")” isn’t finished"
        a.informativeText = "If you quit now, you can go on making it the next time you open Splat Viewer."
        a.addButton(withTitle: "Keep Making It"); a.addButton(withTitle: "Quit")
        return a.runModal() == .alertFirstButtonReturn ? .terminateCancel : .terminateNow
    }
    func application(_ application: NSApplication, open urls: [URL]) { for u in urls { Library.shared.take(u) } }
    func applicationDidFinishLaunching(_ notification: Notification) { Updates.shared.lookQuietly() }
    func applicationDidBecomeActive(_ notification: Notification) { Library.shared.look() }
}
