import SwiftUI
import UniformTypeIdentifiers
import LdgrSwift
#if os(macOS)
import AppKit
#endif

// MARK: - Entry point

extension View {
    /// The plaintext export (R-13): the warning, then the export sheet. Set
    /// `isPresented` to start; the warning is shown every time (FR-002).
    func exportFlow(isPresented: Binding<Bool>, client: LdgrClient, store: VaultDataStore) -> some View {
        modifier(ExportFlow(isPresented: isPresented, client: client, store: store))
    }
}

/// The warning's text (spec 002 FR-002, `contracts/export-ui.md`).
enum ExportWarning {
    static let title = "Export without encryption?"
    static let message = "The file you export isn't encrypted. Anyone, or any app, that gets it can read "
        + "every amount, account, payee, note and tag in it. Once it's saved, ldgr can't protect it or delete it."
}

private struct ExportFlow: ViewModifier {
    @Binding var isPresented: Bool
    let client: LdgrClient
    let store: VaultDataStore

    @State private var model: ExportModel?

    func body(content: Content) -> some View {
        content
            .alert(ExportWarning.title, isPresented: $isPresented) {
                Button("Continue") {
                    guard let session = client.session else { return }
                    model = ExportModel(session: session, vaultName: store.vaultName)
                }
                .accessibilityIdentifier("export.warning.continue")
                Button("Cancel", role: .cancel) {}
                    .accessibilityIdentifier("export.warning.cancel")
            } message: {
                Text(ExportWarning.message)
            }
            // Item-based, so a lock that removes the presenter dismisses the
            // sheet instead of re-rendering it empty (which crashed UIKit's
            // navigation bar after a step change).
            .sheet(item: $model, onDismiss: ExportStaging.purge) { model in
                ExportSheet(model: model, client: client)
            }
    }
}

// MARK: - Sheet

/// Options, the prepared export's review, and saving (`contracts/export-ui.md`).
struct ExportSheet: View {
    @Bindable var model: ExportModel
    let client: LdgrClient

    @Environment(\.dismiss) private var dismiss
    @Environment(\.dynamicTypeSize) private var typeSize
    @State private var tree = AccountTreeModel()
    #if os(iOS)
    @State private var staged: StagedExport?
    #else
    @State private var panel: NSSavePanel?
    #endif

    var body: some View {
        NavigationStack {
            Form {
                switch model.step {
                case .options: options
                case .preparing: preparing
                case .review, .saving: review
                case .done: done
                }
            }
            .formStyle(.grouped)
            .scrollContentBackground(.hidden)
            .background(Color("LedgerGround"))
            .overlay { if model.step == .saving { ProgressView() } }
            .navigationTitle(model.step == .options ? "Export" : "Review Export")
            #if os(iOS)
            .navigationBarTitleDisplayMode(.inline)
            #endif
            .toolbar { toolbar }
        }
        #if os(macOS)
        .frame(minWidth: 640, minHeight: 560)
        #endif
        .privacySensitive()
        .task { await tree.load(client: client, session: model.session) }
        .onDisappear(perform: release)
        #if os(iOS)
        .sheet(item: $staged, onDismiss: pickerClosed) { file in
            DocumentExporter(url: file.url) { saved in
                ExportStaging.purge()
                staged = nil
                model.savingFinished(saved: saved)
            }
            .ignoresSafeArea()
        }
        #endif
        .alert("Couldn't Export", isPresented: Binding(
            get: { model.errorMessage != nil }, set: { if !$0 { model.errorMessage = nil } }
        )) {
            Button("OK") { model.errorMessage = nil }
        } message: {
            Text(model.errorMessage ?? "")
        }
    }

    /// The same two toolbar buttons in every step; only their titles and
    /// actions follow it.
    @ToolbarContentBuilder
    private var toolbar: some ToolbarContent {
        ToolbarItem(placement: .cancellationAction) {
            Button(model.step == .review ? "Back" : "Cancel") {
                if model.step == .review { model.back() } else { cancel() }
            }
            .disabled(model.step == .done || model.step == .saving)
            .accessibilityIdentifier(model.step == .review ? "export.back" : "export.cancel")
        }
        ToolbarItem(placement: .confirmationAction) {
            Button(primaryTitle) { primaryAction() }
                .disabled(!primaryEnabled)
                .macDefaultAction()
                .accessibilityIdentifier(primaryIdentifier)
        }
    }

    private var primaryTitle: String {
        switch model.step {
        case .options, .preparing: "Prepare"
        case .review, .saving: model.content != nil ? saveTitle : "Done"
        case .done: "Done"
        }
    }

    private var primaryIdentifier: String {
        switch model.step {
        case .options, .preparing: "export.prepare"
        case .review, .saving: model.content != nil ? "export.save" : "export.close"
        case .done: "export.done"
        }
    }

    private var primaryEnabled: Bool {
        switch model.step {
        case .options: model.canPrepare
        case .preparing, .saving: false
        case .review, .done: true
        }
    }

    private func primaryAction() {
        switch model.step {
        case .options: Task { await model.prepare(client: client) }
        case .review where model.content != nil: save()
        case .review: cancel()
        case .done: dismiss()
        case .preparing, .saving: break
        }
    }

    private var saveTitle: String {
        #if os(iOS)
        "Save to Files…"
        #else
        "Save…"
        #endif
    }

    // MARK: Options

    @ViewBuilder
    private var options: some View {
            Section {
                Picker("Format", selection: $model.format) {
                    Text("hledger journal").tag(ExportFormat.journal)
                    Text("CSV").tag(ExportFormat.csv)
                }
                .pickerStyle(.segmented)
                .ledgerSegments()
                .labelsHidden()
                .accessibilityIdentifier("export.format")
            } header: {
                Group {
                    Text("Format")
                }
                .foregroundStyle(Color("LedgerMuted"))
            } footer: {
                Group {
                    Text(model.format == .journal
                        ? "Accounts, commodities, prices and transactions. hledger reads it; ldgr can import it again."
                        : "One row per posting, for spreadsheets.")
                }
                .foregroundStyle(Color("LedgerMuted"))
            }

            Section {
                // Segments fit "Dates and accounts"; at accessibility sizes
                // the choices are rows instead (spec 005 D4, D12).
                if typeSize.isAccessibilitySize {
                    Picker("What to export", selection: $model.choosing) { scopeChoices }
                        .pickerStyle(.inline)
                        .labelsHidden()
                        .accessibilityIdentifier("export.scope")
                } else {
                    Picker("What to export", selection: $model.choosing) { scopeChoices }
                        .pickerStyle(.segmented)
                        .ledgerSegments()
                        .labelsHidden()
                        .accessibilityIdentifier("export.scope")
                }
            } header: {
                Group {
                    Text("What to export")
                }
                .foregroundStyle(Color("LedgerMuted"))
            }

            if model.choosing {
                Section {
                    Toggle("From a date", isOn: $model.hasBegin)
                        .accessibilityIdentifier("export.hasBegin")
                    if model.hasBegin {
                        DatePicker("From", selection: $model.begin, displayedComponents: .date)
                            .accessibilityIdentifier("export.begin")
                    }
                    Toggle("Up to a date", isOn: $model.hasEnd)
                        .accessibilityIdentifier("export.hasEnd")
                    if model.hasEnd {
                        DatePicker("To", selection: $model.end, displayedComponents: .date)
                            .accessibilityIdentifier("export.end")
                    }
                } header: {
                    Group {
                        Text("Dates")
                    }
                    .foregroundStyle(Color("LedgerMuted"))
                } footer: {
                    Group {
                        if let error = model.rangeError {
                            Text(error)
                                .foregroundStyle(Color("EmberText"))
                                .accessibilityIdentifier("export.rangeError")
                        } else {
                            Text("Without a start, from the first transaction; without an end, to the latest.")
                        }
                    }
                    .foregroundStyle(Color("LedgerMuted"))
                }

                Section {
                    accountRows
                } header: {
                    Group {
                        Text("Accounts")
                    }
                    .foregroundStyle(Color("LedgerMuted"))
                } footer: {
                    Group {
                        Text("With no account checked, every account is exported. Each checked account gets "
                            + "its opening and closing balances.")
                    }
                    .foregroundStyle(Color("LedgerMuted"))
                }
            }
    }

    @ViewBuilder
    private var scopeChoices: some View {
        Text("Everything").tag(false)
        Text("Dates and accounts").tag(true)
    }

    @ViewBuilder
    private var accountRows: some View {
        ForEach(tree.nodes.filter { !$0.isArchived || model.isSelected($0.accountId ?? "") }) { node in
            accountRow(node)
            if let id = node.accountId, model.isSelected(id), hasChildren(node) {
                Toggle("Include subaccounts", isOn: Binding(
                    get: { model.includesSubaccounts(id) },
                    set: { model.setIncludesSubaccounts(id, $0) }
                ))
                .font(.subheadline)
                .padding(.leading, CGFloat(node.depth + 1) * 14)
                .accessibilityIdentifier("export.subaccounts.\(node.name)")
            }
        }
    }

    private func accountRow(_ node: AccountNode) -> some View {
        let ids = node.accountId.map { [$0] } ?? descendants(of: node)
        let checked = !ids.isEmpty && ids.allSatisfy(model.isSelected)
        return Button {
            if let id = node.accountId { model.toggle(id) } else { model.toggleAll(ids) }
        } label: {
            HStack(spacing: 10) {
                Image(systemName: checked ? "checkmark.circle.fill" : "circle")
                    .foregroundStyle(checked ? Color("AccentFill") : Color("LedgerMuted"))
                    .accessibilityHidden(true)
                Text(node.segment)
                    .foregroundStyle(Color.primary)
                Spacer()
            }
            .padding(.leading, CGFloat(node.depth) * 14)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .accessibilityLabel(node.name)
        .accessibilityAddTraits(checked ? .isSelected : [])
        .accessibilityIdentifier("export.account.\(node.name)")
    }

    private func hasChildren(_ node: AccountNode) -> Bool {
        tree.nodes.contains { $0.name.hasPrefix(node.name + ":") }
    }

    /// The real accounts under an implicit parent.
    private func descendants(of node: AccountNode) -> [String] {
        tree.nodes.filter { $0.name.hasPrefix(node.name + ":") && !$0.isArchived }.compactMap(\.accountId)
    }

    // MARK: Preparing

    private var preparing: some View {
        Section {
            HStack(spacing: 12) {
                ProgressView()
                Text("Preparing…")
            }
            .accessibilityElement(children: .combine)
            .accessibilityIdentifier("export.preparing")
            Button("Cancel") { model.cancelPreparing(client: client) }
                .accessibilityIdentifier("export.cancelPreparing")
        }
    }

    // MARK: Review

    @ViewBuilder
    private var review: some View {
            Section {
                ManifestBoard(
                    route: summaryRoute, figures: figures,
                    ready: model.content != nil, sentence: readiness
                )
                .listRowInsets(EdgeInsets())
                .accessibilityElement(children: .combine)
                .accessibilityIdentifier("export.review.summary")
            }
            if let result = model.result {
                if !result.problems.isEmpty {
                    Section {
                        ForEach(Array(result.problems.enumerated()), id: \.offset) { index, problem in
                            ProblemRow(problem: problem)
                                .accessibilityIdentifier("export.problem.\(index)")
                        }
                    } header: {
                        Group {
                            Text("Can't export yet")
                                .accessibilityIdentifier("export.problems")
                        }
                        .foregroundStyle(Color("LedgerMuted"))
                    } footer: {
                        Group {
                            Text("These can't be written exactly. Edit them, then try again.")
                        }
                        .foregroundStyle(Color("LedgerMuted"))
                    }
                }
                if !result.notices.isEmpty {
                    Section {
                        ForEach(result.notices, id: \.kind) { notice in
                            Label(noticeText(notice), systemImage: "exclamationmark.triangle")
                                .foregroundStyle(Color("EmberText"))
                                .accessibilityIdentifier("export.notice.\(notice.kind.rawValue)")
                        }
                    }
                }
                if !result.reconciliation.isEmpty {
                    Section {
                        #if os(macOS)
                        if !typeSize.isAccessibilitySize { ReconciliationHeadings() }
                        #endif
                        ForEach(result.reconciliation) { line in
                            ReconciliationRow(line: line)
                        }
                    } header: {
                        Group {
                            Text("Reconciliation")
                                .accessibilityIdentifier("export.reconciliation")
                        }
                        .foregroundStyle(Color("LedgerMuted"))
                    } footer: {
                        Group {
                            Text("The file starts from these opening balances and checks these closing balances.")
                        }
                        .foregroundStyle(Color("LedgerMuted"))
                    }
                }
            }
    }

    private var summaryRoute: String {
        let format = model.format == .journal ? "hledger journal" : "CSV"
        guard let r = model.result, let first = r.firstDate, let last = r.lastDate else {
            return "vault \u{2192} \(format)"
        }
        return "vault \u{2192} \(format) · \(Self.civil(first)) – \(Self.civil(last))"
    }

    private var figures: [(label: String, value: String)] {
        let r = model.result
        var figures = [("Transactions", "\(r?.transactions ?? 0)"), ("Postings", "\(r?.postings ?? 0)")]
        if let r, !r.reconciliation.isEmpty {
            figures.append(("Accounts", "\(Set(r.reconciliation.map(\.accountId)).count)"))
        }
        return figures
    }

    private var readiness: String {
        guard let r = model.result else { return "" }
        if r.problems.isEmpty { return "Ready to save. The file isn't encrypted." }
        return r.problems.count == 1 ? "1 problem stops the export." : "\(r.problems.count) problems stop the export."
    }

    private func noticeText(_ n: ExportNotice) -> String {
        switch n.kind {
        case .staleAssertion:
            return n.count == 1
                ? "1 balance assertion no longer holds. It's kept as a comment in the file."
                : "\(n.count) balance assertions no longer hold. They're kept as comments in the file."
        case .assertionOutsideSelection:
            return n.count == 1
                ? "1 balance assertion on an account outside the selection is kept as a comment."
                : "\(n.count) balance assertions on accounts outside the selection are kept as comments."
        }
    }

    static func civil(_ s: String) -> String {
        guard let date = CivilDate.date(from: s) else { return s }
        return date.formatted(date: .abbreviated, time: .omitted)
    }

    // MARK: Done

    private var done: some View {
        Section {
            Label("Exported", systemImage: "checkmark.circle")
                .font(.headline)
                .accessibilityIdentifier("export.exported")
            Text("The file is where you saved it, unencrypted. ldgr kept no copy.")
                .foregroundStyle(.secondary)
        }
    }

    // MARK: Actions

    /// Cancel: drop the bytes and close.
    private func cancel() {
        model.discard(client: client)
        release()
        dismiss()
    }

    /// The sheet went away (Cancel, a lock replacing the views, or a swipe):
    /// stop a running export, close the save panel and empty the staging
    /// folder. No view state changes here: UIKit is tearing the sheet down,
    /// and the model, with its bytes, goes with it.
    private func release() {
        if model.step == .preparing { client.cancelExport() }
        #if os(macOS)
        panel?.cancel(nil)
        #endif
        ExportStaging.purge()
    }

    private func save() {
        guard let data = model.content else { return }
        model.savingStarted()
        #if DEBUG
        if let directory = UITestHooks.exportDirectory {
            let error = UITestHooks.saveExport(data, named: model.suggestedFileName, in: directory)
            model.savingFinished(saved: error == nil, error: error)
            return
        }
        #endif
        #if os(iOS)
        do {
            let url = try ExportStaging.stage(data, named: model.suggestedFileName)
            #if DEBUG
            if UITestHooks.holdsExport { return }
            #endif
            staged = StagedExport(url: url)
        } catch {
            model.savingFinished(saved: false, error: error.localizedDescription)
        }
        #else
        presentSavePanel(data)
        #endif
    }

    #if os(iOS)
    /// The picker went away without reporting (for example a lock).
    private func pickerClosed() {
        ExportStaging.purge()
        if model.step == .saving { model.savingFinished(saved: false) }
    }
    #endif

    #if os(macOS)
    private func presentSavePanel(_ data: Data) {
        let panel = NSSavePanel()
        panel.nameFieldStringValue = model.suggestedFileName
        panel.allowedContentTypes = [model.format == .journal
            ? (UTType(filenameExtension: "journal") ?? .plainText) : .commaSeparatedText]
        panel.canCreateDirectories = true
        panel.isExtensionHidden = false
        self.panel = panel
        let finish: (NSApplication.ModalResponse) -> Void = { response in
            self.panel = nil
            guard response == .OK, let url = panel.url else {
                model.savingFinished(saved: false)
                return
            }
            let error = MacExportWriter.write(data, to: url)
            model.savingFinished(saved: error == nil, error: error)
        }
        if let window = NSApp.keyWindow {
            panel.beginSheetModal(for: window, completionHandler: finish)
        } else {
            panel.begin(completionHandler: finish)
        }
    }
    #endif
}

#if os(macOS)
/// Writes the bytes straight to the file the owner chose (research R8): no
/// copy in the app's container. A failed write removes the partial file.
enum MacExportWriter {
    static func write(_ data: Data, to url: URL) -> String? {
        do {
            try data.write(to: url)
            return nil
        } catch {
            try? FileManager.default.removeItem(at: url)
            return "The file couldn't be saved: \(error.localizedDescription)"
        }
    }
}
#endif

// MARK: - Rows

private struct ProblemRow: View {
    let problem: ExportProblem

    var body: some View {
        HStack(alignment: .firstTextBaseline, spacing: 12) {
            Image(systemName: "exclamationmark.octagon")
                .foregroundStyle(Color("EmberText"))
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                if let date = problem.date {
                    Text(ExportSheet.civil(date))
                        .font(.caption.monospacedDigit())
                        .foregroundStyle(.secondary)
                }
                if let title = problem.description ?? problem.accountName ?? problem.commodity {
                    Text(title.isEmpty ? "(no description)" : title)
                        .font(.body.weight(.semibold))
                }
                Text(problem.reason)
                    .font(.subheadline)
                    .foregroundStyle(Color("EmberText"))
            }
        }
        .accessibilityElement(children: .combine)
    }
}

#if os(macOS)
/// Column headings over the Mac's one-line reconciliation rows.
private struct ReconciliationHeadings: View {
    var body: some View {
        HStack {
            Spacer()
            ForEach(["Opening", "Increases", "Decreases", "Closing"], id: \.self) { title in
                Text(title).frame(width: 104, alignment: .trailing)
            }
        }
        .font(.caption)
        .foregroundStyle(Color("LedgerMuted"))
        .accessibilityHidden(true)
    }
}
#endif

private struct ReconciliationRow: View {
    let line: ReconciliationLine
    @Environment(\.displayPrecisions) private var precisions
    @Environment(\.dynamicTypeSize) private var typeSize

    var body: some View {
        Group {
            if let commodity = line.commodity {
                #if os(macOS)
                if !typeSize.isAccessibilitySize { wide(commodity) } else { stacked(commodity) }
                #else
                stacked(commodity)
                #endif
            } else {
                VStack(alignment: .leading, spacing: 2) {
                    Text(AccountPicker.breakable(line.accountName)).font(.body.weight(.semibold))
                    Text("No balance or activity").font(.subheadline).foregroundStyle(Color("LedgerMuted"))
                }
            }
        }
        .accessibilityElement(children: .ignore)
        .accessibilityLabel(spoken)
        .accessibilityIdentifier("export.line.\(line.accountName).\(line.commodity ?? "-")")
    }

    /// As shown: the commodity's precision and the true minus.
    private func amount(_ value: String, _ commodity: String) -> String {
        CommodityAmount.trueMinus(precisions.number(value, commodity: commodity))
    }

    private func stacked(_ commodity: String) -> some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack(alignment: .firstTextBaseline) {
                Text(AccountPicker.breakable(line.accountName)).font(.body.weight(.semibold))
                Text(commodity).font(.caption).foregroundStyle(Color("LedgerMuted"))
            }
            figure("Opening", line.opening, commodity)
            figure("Increases", line.increases, commodity)
            figure("Decreases", line.decreases, commodity)
            Divider()
            figure("Closing", line.closing, commodity).fontWeight(.semibold)
        }
    }

    private func figure(_ label: String, _ value: String, _ commodity: String) -> some View {
        let layout = typeSize.isAccessibilitySize
            ? AnyLayout(VStackLayout(alignment: .leading, spacing: 2))
            : AnyLayout(HStackLayout())
        return layout {
            Text(label)
            if !typeSize.isAccessibilitySize { Spacer() }
            Text(amount(value, commodity))
                .monospacedDigit()
                .foregroundStyle(Color("LedgerInk"))
        }
        .font(.subheadline)
    }

    private func wide(_ commodity: String) -> some View {
        HStack(alignment: .firstTextBaseline) {
            HStack(alignment: .firstTextBaseline, spacing: 6) {
                Text(AccountPicker.breakable(line.accountName))
                Text(commodity).font(.caption).foregroundStyle(Color("LedgerMuted"))
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            Group {
                Text(amount(line.opening, commodity))
                Text(amount(line.increases, commodity))
                Text(amount(line.decreases, commodity))
                Text(amount(line.closing, commodity)).fontWeight(.semibold)
            }
            .monospacedDigit()
            .foregroundStyle(Color("LedgerInk"))
            .frame(width: 104, alignment: .trailing)
        }
    }

    private var spoken: String {
        guard let c = line.commodity else { return "\(line.accountName): no balance or activity" }
        return "\(line.accountName), \(c): opening \(amount(line.opening, c)), "
            + "increases \(amount(line.increases, c)), decreases \(amount(line.decreases, c)), "
            + "closing \(amount(line.closing, c))"
    }
}

// MARK: - iPhone document picker

#if os(iOS)
struct StagedExport: Identifiable {
    let url: URL
    var id: String { url.path }
}

/// Save to Files: the system's export picker copies the staged file to the
/// folder the owner picks (research R8). No share sheet (D1).
struct DocumentExporter: UIViewControllerRepresentable {
    let url: URL
    let finished: (Bool) -> Void

    func makeUIViewController(context: Context) -> UIDocumentPickerViewController {
        let picker = UIDocumentPickerViewController(forExporting: [url], asCopy: true)
        picker.delegate = context.coordinator
        picker.shouldShowFileExtensions = true
        return picker
    }

    func updateUIViewController(_ controller: UIDocumentPickerViewController, context: Context) {}

    func makeCoordinator() -> Coordinator { Coordinator(finished: finished) }

    final class Coordinator: NSObject, UIDocumentPickerDelegate {
        let finished: (Bool) -> Void
        init(finished: @escaping (Bool) -> Void) { self.finished = finished }

        func documentPicker(_ controller: UIDocumentPickerViewController, didPickDocumentsAt urls: [URL]) {
            finished(!urls.isEmpty)
        }

        func documentPickerWasCancelled(_ controller: UIDocumentPickerViewController) {
            finished(false)
        }
    }
}
#endif
