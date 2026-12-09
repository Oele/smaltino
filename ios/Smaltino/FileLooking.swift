import QuickLook
import SwiftUI
import UniformTypeIdentifiers

/// A file of a message, fetched to be looked at (`Session.file`): shown in QuickLook where it
/// is of a kind that shows nothing but itself. A web page, a drawing (SVG) or a web archive is
/// not opened here: QuickLook runs what a page holds and fetches what a drawing names, and
/// such a file from someone else is theirs to fill. It is offered to be saved or shared
/// instead, to be opened elsewhere by whoever chooses to. As the web app makes such a file's
/// blob of no kind a browser shows (`files.ts`). Once looked at, the copy is cleared away
/// (`Session.letGo`): it is the file as it was decrypted.
struct LooksAtFile: ViewModifier {
    @Binding var file: URL?
    @State private var previewed: URL?
    @State private var offered: OfferedFile?

    func body(content: Content) -> some View {
        content
            .quickLookPreview($previewed)
            .sheet(item: $offered) { file in
                FileNotOpened(file: file.url) { offered = nil }
                    .onDisappear { Session.letGo(file.url) }
            }
            .onChange(of: file) { _, now in
                guard let now else { return }
                file = nil
                if opensHere(now) {
                    previewed = now
                } else {
                    offered = OfferedFile(url: now)
                }
            }
            .onChange(of: previewed) { before, now in
                if now == nil, let before { Session.letGo(before) }
            }
    }
}

extension View {
    /// Shows `file` when it is set, as `LooksAtFile` has it.
    func looksAtFile(_ file: Binding<URL?>) -> some View {
        modifier(LooksAtFile(file: file))
    }
}

/// Whether QuickLook may show `file`: not a web page, a drawing or a web archive, by the kind
/// its name says (which is what QuickLook goes by).
func opensHere(_ file: URL) -> Bool {
    guard let kind = UTType(filenameExtension: file.pathExtension) else { return true }
    let refused: [UTType] = [.html, .svg, .webArchive] + [UTType("public.xhtml")].compactMap { $0 }
    return !refused.contains { kind.conforms(to: $0) }
}

private struct OfferedFile: Identifiable {
    let url: URL
    var id: URL { url }
}

/// A file that is not opened here, offered to be saved or shared.
private struct FileNotOpened: View {
    let file: URL
    let close: () -> Void

    var body: some View {
        NavigationStack {
            Form {
                Section {
                    ShareLink(item: file) {
                        Label(t("Save or share"), systemImage: "square.and.arrow.up")
                    }
                    .accessibilityIdentifier("file-save-or-share")
                } footer: {
                    Text(t("smaltino does not open a file of this kind itself: it could run what its sender put in it. Save it or share it to open it elsewhere."))
                        .formNote()
                        .accessibilityIdentifier("file-not-opened")
                }
                .raised()
            }
            .surfaces()
            .navigationTitle(file.lastPathComponent)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) {
                    Button(t("Close"), action: close).onGlass().accessibilityIdentifier("file-not-opened-close")
                }
            }
        }
        .presentationDetents([.medium])
    }
}
