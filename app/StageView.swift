import SwiftUI

/// One splat, filling the window.
struct StageView: View {
    let file: URL
    private let stage = Stage.shared
    @Environment(\.dismiss) private var dismiss
    @AppStorage("adjust") private var adjusting = false
    @AppStorage("knows how to move") private var knows = false

    var body: some View {
        SplatPicture()
            .overlay {
                // the cover stands in until the splat itself is on screen
                if !stage.state.drawn, !stage.failed {
                    ZStack { Rectangle().fill(.black); if let p = Covers.shared.all[file]?.picture { Color.clear.overlay { Image(nsImage: p).resizable().scaledToFill() }.clipped() } }
                        .transition(.opacity)
                }
            }
            .animation(.easeOut(duration: 0.25), value: stage.state.drawn)
            .ignoresSafeArea()
            .overlay(alignment: .bottom) {
                if stage.state.drawn, !knows {
                    Text("Drag to look around. Scroll to move closer.").padding(.horizontal, 18).padding(.vertical, 11).glassEffect().padding(.bottom, 24).allowsHitTesting(false).transition(.opacity)
                }
            }
            .animation(.default, value: knows)
            .overlay(alignment: .bottomTrailing) { SettingsButton() }
            .overlay {
                if stage.failed {
                    ContentUnavailableView { Label("“\(name)” Can’t Be Opened", systemImage: "exclamationmark.triangle") } description: { Text(stage.trouble) } actions: { Button("Show in Finder") { NSWorkspace.shared.activateFileViewerSelecting([file]) } }
                }
            }
            .navigationTitle(name)
            .navigationSubtitle(stage.ready ? splatCount(Int(stage.state.splats)) : stage.failed ? "" : "Opening…")
            .toolbar {
                ToolbarItemGroup {
                    Button("Reset View", systemImage: "arrow.counterclockwise") { stage.goHome() }.help("Go back to the opening view").disabled(!stage.ready || stage.state.home)
                    Button("Save Picture", systemImage: "camera") { stage.savePicture() }.help("Save this view as a picture").disabled(!stage.ready)
                }
                ToolbarSpacer(.fixed)
                ToolbarItem { Button("Adjust", systemImage: "slider.horizontal.3") { adjusting.toggle() }.help("Show or hide light, lens and file details").disabled(stage.failed) }
            }
            .toolbarBackgroundVisibility(.hidden, for: .windowToolbar)
            .windowToolbarFullScreenVisibility(.onHover)
            .inspector(isPresented: Binding { adjusting && !stage.failed } set: { adjusting = $0 }) { Adjustments(file: file).inspectorColumnWidth(min: 250, ideal: 270, max: 340) }
            .onAppear { stage.view.leave = { dismiss() }; stage.view.touched = { if !knows { knows = true } } }
    }
    private var name: String { file.deletingPathExtension().lastPathComponent }
}

private struct Adjustments: View {
    let file: URL
    @Bindable private var stage = Stage.shared
    @AppStorage("sharp") private var sharp = false

    var body: some View {
        Form {
            Section {
                Dial(name: "Light", text: Double(stage.light).formatted(.percent.precision(.fractionLength(0))), value: $stage.light, range: 0.5...3)
                Dial(name: "Lens", text: "\(Int(stage.lens.rounded())) mm", value: $stage.lens, range: 14...200)
            }
            Section {
                LabeledContent("Opening View") { Button("Use This View") { stage.keepView() }.disabled(stage.state.home) }
                LabeledContent("Way Up") { Button("Turn") { stage.nextUp() }.help("Use this if the splat is on its side or upside down") }
                Toggle(isOn: $sharp) { Text("Full Sharpness"); Text("Keeps every detail while moving, but turns less smoothly.") }.onChange(of: sharp) { stage.setSharp(sharp) }
            }
            Section("File") {
                let v = try? file.resourceValues(forKeys: [.fileSizeKey, .contentModificationDateKey])
                LabeledContent("Splats", value: Int(stage.state.splats).formatted())
                LabeledContent("Size", value: (v?.fileSize ?? 0).formatted(.byteCount(style: .file)))
                LabeledContent("Modified", value: (v?.contentModificationDate ?? .now).formatted(date: .abbreviated, time: .omitted))
                LabeledContent("Folder") { Button(file.deletingLastPathComponent().lastPathComponent) { NSWorkspace.shared.activateFileViewerSelecting([file]) }.buttonStyle(.link).help("Show in Finder") }
            }
            LutSection()
        }
        .formStyle(.grouped)
        .disabled(!stage.ready)
    }
}

/// A slider that moves in even steps of "times brighter" or "times longer".
private struct Dial: View {
    let name: String, text: String
    @Binding var value: Float
    let range: ClosedRange<Float>
    var body: some View {
        VStack(spacing: 6) {
            LabeledContent(name) { Text(text).monospacedDigit() }
            Slider(value: Binding { log(min(max(value, range.lowerBound), range.upperBound)) } set: { value = exp($0) }, in: log(range.lowerBound)...log(range.upperBound)) { Text(name) }.labelsHidden()
        }
    }
}

struct MovingAround: View {
    @Environment(\.dismiss) private var dismiss
    private let ways = [("Look around", "Drag"), ("Move closer or further", "Scroll or pinch"), ("Slide sideways", "Right-drag, or Shift-drag"), ("Turn around a spot", "Double-click it"), ("Walk", "W A S D"), ("Go down or up", "Q or E"), ("Reset the view", "R"), ("Change the light", "B"), ("Change the lens", "[ or ]"), ("Try the next LUT", "L"), ("Back to the library", "Esc")]
    var body: some View {
        Form { ForEach(ways, id: \.0) { LabeledContent($0.0, value: $0.1) } }
            .formStyle(.grouped).scrollDisabled(true).fixedSize(horizontal: false, vertical: true).frame(width: 420)
            .navigationTitle("Moving Around")
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
    }
}
