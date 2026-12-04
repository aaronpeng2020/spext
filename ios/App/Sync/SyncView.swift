import SpextCore
import SwiftUI

/// Settings › Sync: the desktop's Sync page (`src/spext/sync/SyncSettings.tsx`) for iPhone.
/// Start a sync, or join one (scan the desktop's Add device QR code or paste its link; the
/// preview always comes before joining), status and Sync now, Add device, devices (revoke,
/// lost device), stop, advanced and diagnostics.
struct SyncView: View {
    @State private var sync = SyncService.shared
    /// A `spext://sync/join` link opened from outside: it only fills in the join page.
    var incoming: String?

    var body: some View {
        ScrollViewReader { scroller in
        List {
            Section {
                Text("sync.intro")
                Text("sync.introE2e").font(.footnote).foregroundStyle(.secondary)
                Text("sync.introServer").font(.footnote).foregroundStyle(.secondary)
                Text("sync.introWhat").font(.footnote).foregroundStyle(.secondary)
                Link("sync.setupDoc", destination: URL(string: "https://github.com/aaronpeng2020/spext/blob/main/docs/sync-setup.md")!)
                    .font(.footnote)
            }
            switch sync.phase {
            case .off:
                SyncSetupSections(sync: sync, incoming: incoming)
            case .keyUnavailable:
                KeyUnavailableSection(sync: sync)
                StopSection(sync: sync)
            default:
                SyncStatusSection(sync: sync)
                AddDeviceSection(sync: sync)
                DevicesSection(sync: sync)
                StopSection(sync: sync)
            }
            AdvancedSection(sync: sync)
            if sync.phase.isOn { DiagnosticsSection(sync: sync) }
        }
        // A preview below the fold (a pasted or opened link) comes into view: it's what to read
        // before "Join".
        .onChange(of: sync.join.isPreview) { _, isPreview in
            if isPreview { withAnimation { scroller.scrollTo(JoinPreviewSection.anchor, anchor: .top) } }
        }
        }
        .navigationTitle("sync.title")
        .onAppear {
            if sync.phase == .off, sync.config.isOn { sync.resume() }
            Task { await sync.refreshStatus() }
            #if DEBUG && targetEnvironment(simulator)
            SimulatorDemo.autoJoinIfAsked(sync, link: incoming)
            #endif
        }
        .sheet(item: Binding(get: { sync.rotated.map(RotatedItem.init) }, set: { if $0 == nil { sync.dismissRotation() } })) { item in
            RotatedSheet(rotation: item.rotation) { sync.dismissRotation() }
        }
    }
}

private struct RotatedItem: Identifiable {
    let rotation: SyncRotation
    var id: String { rotation.pairing.spaceId }
}

enum SyncFormat {
    static func time(_ ms: Int64) -> String {
        Date(timeIntervalSince1970: TimeInterval(ms) / 1000).formatted(date: .abbreviated, time: .shortened)
    }

    static func host(_ server: String) -> String {
        URL(string: server)?.host ?? server
    }

    static func error(_ e: SyncUIError) -> String {
        String(localized: String.LocalizationValue(SyncLogic.errorKey(e.code)), bundle: .spext)
    }

    static func fix(_ e: SyncUIError) -> String? {
        SyncLogic.fixKey(e.code).map { String(localized: String.LocalizationValue($0), bundle: .spext) }
    }
}

/// An error and what to do about it.
struct SyncErrorView: View {
    let error: SyncUIError

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(SyncFormat.error(error)).foregroundStyle(.red)
            if let fix = SyncFormat.fix(error) { Text(fix).foregroundStyle(.secondary) }
        }
        .font(.footnote)
        .accessibilityIdentifier("sync.error")
    }
}

// MARK: - Off: start or join

private struct SyncSetupSections: View {
    @Bindable var sync: SyncService
    var incoming: String?
    enum Mode: Hashable { case join, start }
    @State private var mode: Mode = .join
    @State private var server = ""
    @State private var invite = ""
    @State private var deviceName = ""
    @State private var pasted = ""
    @State private var scanning = false

    var body: some View {
        Section {
            Picker("sync.title", selection: $mode) {
                Text("sync.join.title").tag(Mode.join)
                Text("sync.start.title").tag(Mode.start)
            }
            .pickerStyle(.segmented)
            .listRowBackground(Color.clear)
        }
        Section {
            TextField("sync.deviceName", text: $deviceName, prompt: Text(verbatim: sync.defaultDeviceName))
                .accessibilityIdentifier("sync.deviceName")
        }
        if mode == .start {
            startSection
        } else {
            joinSections
        }
        if let error = sync.actionError {
            Section { SyncErrorView(error: error) }
        }
        Color.clear.frame(height: 0).listRowBackground(Color.clear)
            .onAppear {
                if server.isEmpty { server = sync.config.server }
                if deviceName.isEmpty { deviceName = sync.config.deviceName }
                if let incoming, pasted.isEmpty {
                    pasted = incoming
                    mode = .join
                }
            }
    }

    private var addressProblem: SyncLogic.AddressProblem? {
        SyncLogic.addressProblem(server, allowInsecure: sync.config.allowInsecureHttp)
    }

    @ViewBuilder private var startSection: some View {
        Section {
            TextField("sync.start.server", text: $server, prompt: Text(verbatim: "https://sync.example.com"))
                .keyboardType(.URL).textInputAutocapitalization(.never).autocorrectionDisabled()
                .accessibilityIdentifier("sync.server")
            TextField("sync.start.invite", text: $invite)
                .textInputAutocapitalization(.never).autocorrectionDisabled()
            if !server.isEmpty, let problem = addressProblem {
                Text(LocalizedStringKey.dynamic("sync.address.\(problem.rawValue)")).font(.footnote).foregroundStyle(.orange)
            }
            Button(sync.busy ? "sync.start.busy" : "sync.start.button") {
                Task { _ = await sync.start(server: server, invite: invite, deviceName: deviceName) }
            }
            .disabled(sync.busy || addressProblem != nil)
            .accessibilityIdentifier("sync.start")
        } header: {
            Text("sync.start.title")
        } footer: {
            Text("sync.start.description")
        }
    }

    @ViewBuilder private var joinSections: some View {
        switch sync.join {
        case .input, .previewing, .error:
            Section {
                TextField("sync.join.paste", text: $pasted, axis: .vertical)
                    .lineLimit(2...4)
                    .textInputAutocapitalization(.never).autocorrectionDisabled()
                    .accessibilityIdentifier("sync.join.text")
                HStack {
                    Button { scanning = true } label: { Label("sync.scan.button", systemImage: "qrcode.viewfinder") }
                        .buttonStyle(.bordered)
                    Button {
                        if let text = UIPasteboard.general.string { pasted = text }
                    } label: { Label("sync.join.pasteButton", systemImage: "doc.on.clipboard") }
                        .buttonStyle(.bordered)
                }
                if SyncLogic.pastedKind(pasted) == .code {
                    TextField("sync.join.server", text: $server, prompt: Text(verbatim: "https://sync.example.com"))
                        .keyboardType(.URL).textInputAutocapitalization(.never).autocorrectionDisabled()
                }
                if case .error(let e) = sync.join { SyncErrorView(error: e) }
                Button(sync.join == .previewing ? "sync.join.previewing" : "sync.join.previewButton") {
                    if case .error = sync.join { sync.join = sync.join.reduce(.back) }
                    Task { await sync.previewJoin(text: pasted, server: server) }
                }
                .disabled(pasted.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || sync.join == .previewing)
                .accessibilityIdentifier("sync.join.preview")
            } header: {
                Text("sync.join.title")
            } footer: {
                Text("sync.join.description")
            }
            .sheet(isPresented: $scanning) {
                QRScanSheet { text in pasted = text }
            }
        case .preview(let p, let upload):
            JoinPreviewSection(preview: p, upload: upload, sync: sync, deviceName: deviceName)
                .id(JoinPreviewSection.anchor)
        case .joining(let p):
            Section {
                LabeledContent("sync.join.server", value: p.host)
                HStack { ProgressView(); Text("sync.join.joining") }
                if let progress = sync.progress { SyncProgressLine(progress: progress) }
            }
        case .done:
            EmptyView()
        }
    }
}

/// The preview: where this device would join, and what it means. Nothing is joined until "Join".
private struct JoinPreviewSection: View {
    static let anchor = "sync.join.preview.section"
    let preview: JoinPreview
    let upload: Bool
    let sync: SyncService
    let deviceName: String

    var body: some View {
        Section {
            LabeledContent("sync.join.server") {
                VStack(alignment: .trailing) {
                    Text(preview.host).accessibilityIdentifier("sync.preview.host")
                    Text(preview.secure ? "sync.join.https" : "sync.join.http")
                        .font(.caption).foregroundStyle(preview.secure ? Color.secondary : Color.orange)
                }
            }
            if preview.localRecords > 0 {
                Text(String(format: String(localized: "sync.join.localRecords %lld", bundle: .spext), Int64(preview.localRecords)))
                    .font(.footnote)
            }
            ForEach(SyncLogic.previewWarnings(preview), id: \.self) { key in
                Text(LocalizedStringKey(key)).font(.footnote).foregroundStyle(key == "sync.join.insecure" ? Color.orange : Color.secondary)
            }
            Text("sync.join.trust").font(.footnote).foregroundStyle(.orange)
            if !preview.sameSpace && preview.localRecords > 0 {
                Toggle("sync.join.skipUpload", isOn: Binding(get: { !upload }, set: { sync.setUploadExisting(!$0) }))
                    .font(.footnote)
                    .accessibilityIdentifier("sync.join.skipUpload")
            }
            Button("sync.join.confirm") {
                Task { _ = await sync.confirmJoin(deviceName: deviceName) }
            }
            .bold()
            .accessibilityIdentifier("sync.join.confirm")
            Button("sync.cancel", role: .cancel) {
                Task { await sync.cancelJoin() }
            }
        } header: {
            Text("sync.join.title")
        }
    }
}

struct SyncProgressLine: View {
    let progress: SyncProgress

    var body: some View {
        switch progress {
        case .pulling(let cursor, let head):
            Text(String(format: String(localized: "sync.progress.pull %lld %lld", bundle: .spext), Int64(cursor), Int64(head)))
                .font(.footnote).foregroundStyle(.secondary)
        case .pushing(let done, let remaining):
            Text(String(format: String(localized: "sync.progress.push %lld %lld", bundle: .spext), Int64(done), Int64(remaining)))
                .font(.footnote).foregroundStyle(.secondary)
        }
    }
}

// MARK: - On

private struct SyncStatusSection: View {
    let sync: SyncService

    var body: some View {
        Section {
            HStack {
                statusText
                Spacer()
                if sync.phase == .syncing { ProgressView() }
            }
            .accessibilityIdentifier("sync.status")
            LabeledContent("sync.serverLabel", value: SyncFormat.host(sync.config.server))
            if let pending = sync.status?.pendingPush, pending > 0 {
                Text(String(format: String(localized: "sync.pending %lld", bundle: .spext), Int64(pending)))
                    .font(.footnote).foregroundStyle(.secondary)
            }
            if let progress = sync.progress { SyncProgressLine(progress: progress) }
            switch sync.phase {
            case .retrying(let e), .stopped(let e): SyncErrorView(error: e)
            default: EmptyView()
            }
            if let skew = sync.lastReport?.clockSkewMs, SyncLogic.clockSkewWarning(skew) {
                Text(String(format: String(localized: "sync.clockSkew %lld", bundle: .spext), Int64(abs(skew) / 60_000)))
                    .font(.footnote).foregroundStyle(.orange)
            }
            if let open = sync.lastReport?.oldSpacesOpen, open > 0 {
                Text("sync.oldSpaceOpen").font(.footnote).foregroundStyle(.orange)
            }
            Button("sync.syncNow") { Task { await sync.syncNow() } }
                .disabled(sync.phase == .syncing)
                .accessibilityIdentifier("sync.syncNow")
            if sync.config.skippedUpload {
                Button("sync.uploadExisting") { Task { await sync.uploadExisting() } }
            }
            if let error = sync.actionError { SyncErrorView(error: error) }
        }
    }

    @ViewBuilder private var statusText: some View {
        switch sync.phase {
        case .idle(let last?):
            Text(String(format: String(localized: "sync.status.syncedAt %@", bundle: .spext), SyncFormat.time(last)))
        default:
            Text(LocalizedStringKey(sync.phase.statusKey))
        }
    }
}

private struct KeyUnavailableSection: View {
    let sync: SyncService
    @State private var code = ""

    var body: some View {
        Section {
            Text("sync.status.keyUnavailable").foregroundStyle(.orange)
            Text("sync.key.explain").font(.footnote)
            Button("sync.key.retry") { sync.retryKey() }
            TextField("sync.key.restore", text: $code, axis: .vertical)
                .textInputAutocapitalization(.never).autocorrectionDisabled()
            Button("sync.key.restoreButton") { Task { _ = await sync.restoreKey(code) } }
                .disabled(code.isEmpty)
            if let error = sync.actionError { SyncErrorView(error: error) }
        }
    }
}

private struct AddDeviceSection: View {
    let sync: SyncService
    @State private var pairing: SyncPairing?
    @State private var copied = false

    var body: some View {
        Section {
            if let pairing {
                Text("sync.pairing.warning").font(.footnote).foregroundStyle(.orange)
                if let image = QRCode.image(pairing.link) {
                    Image(uiImage: image).interpolation(.none).resizable().scaledToFit()
                        .frame(maxWidth: 240).frame(maxWidth: .infinity)
                        .accessibilityLabel(Text("sync.pairing.qrAlt"))
                }
                Text("sync.pairing.scan").font(.footnote)
                Text(pairing.link).font(.caption.monospaced()).textSelection(.enabled)
                Button(copied ? "sync.pairing.copied" : "sync.pairing.copy") {
                    UIPasteboard.general.string = pairing.link
                    copied = true
                }
                Text(String(format: String(localized: "sync.pairing.codeHint %@", bundle: .spext), pairing.server)).font(.footnote)
                Text(pairing.keyCode).font(.caption.monospaced()).textSelection(.enabled)
                Button("sync.pairing.hide") {
                    self.pairing = nil
                    copied = false
                }
            } else {
                Button("sync.addDevice.button") { pairing = sync.pairing() }
                    .accessibilityIdentifier("sync.addDevice")
            }
        } header: {
            Text("sync.addDevice.title")
        } footer: {
            Text("sync.addDevice.description")
        }
    }
}

private struct DevicesSection: View {
    let sync: SyncService
    @State private var confirming: (device: SyncDevice, lost: Bool)?

    var body: some View {
        Section {
            ForEach(sync.devices, id: \.id) { d in
                VStack(alignment: .leading, spacing: 2) {
                    HStack {
                        Text(d.verified ? (d.name.isEmpty ? d.platform : d.name) : String(localized: "sync.devices.unverified", bundle: .spext))
                            .foregroundStyle(d.verified ? Color.primary : Color.orange)
                        if d.thisDevice { Text("sync.devices.thisDevice").font(.caption).foregroundStyle(.secondary) }
                        if d.revoked { Text("sync.devices.revoked").font(.caption).foregroundStyle(.red) }
                    }
                    if !d.verified { Text("sync.devices.unverifiedHint").font(.caption).foregroundStyle(.secondary) }
                    if d.lastSeen > 0 {
                        Text(String(format: String(localized: "sync.devices.lastSeen %@", bundle: .spext), SyncFormat.time(d.lastSeen)))
                            .font(.caption).foregroundStyle(.secondary)
                    }
                }
                .swipeActions {
                    if !d.thisDevice && !d.revoked {
                        Button("sync.devices.revoke", role: .destructive) { confirming = (d, false) }
                        Button("sync.devices.lost") { confirming = (d, true) }.tint(.orange)
                    }
                }
            }
            Button("sync.devices.refresh") { Task { await sync.loadDevices() } }
        } header: {
            Text("sync.devices.title")
        } footer: {
            Text("sync.devices.swipeHint")
        }
        .task { await sync.loadDevices() }
        .confirmationDialog(
            confirming?.lost == true ? "sync.devices.lostExplain" : "sync.devices.revokeExplain",
            isPresented: Binding(get: { confirming != nil }, set: { if !$0 { confirming = nil } }),
            titleVisibility: .visible
        ) {
            if let c = confirming {
                Button(c.lost ? "sync.devices.lostConfirm" : "sync.devices.revokeConfirm", role: .destructive) {
                    Task {
                        if c.lost { await sync.lostDevice(c.device.id) } else { await sync.revoke(c.device.id) }
                    }
                }
            }
        }
    }
}

private struct RotatedSheet: View {
    let rotation: SyncRotation
    let done: () -> Void

    var body: some View {
        NavigationStack {
            List {
                Section {
                    Text("sync.rotated.rejoin")
                    if !rotation.oldSpaceClosed { Text("sync.oldSpaceOpen").foregroundStyle(.orange) }
                    if let image = QRCode.image(rotation.pairing.link) {
                        Image(uiImage: image).interpolation(.none).resizable().scaledToFit()
                            .frame(maxWidth: 240).frame(maxWidth: .infinity)
                    }
                    Text(rotation.pairing.link).font(.caption.monospaced()).textSelection(.enabled)
                    Button("sync.pairing.copy") { UIPasteboard.general.string = rotation.pairing.link }
                    Text("sync.pairing.warning").font(.footnote).foregroundStyle(.orange)
                }
            }
            .navigationTitle("sync.rotated.title")
            .toolbar { Button("common.done", action: done) }
        }
    }
}

private struct StopSection: View {
    let sync: SyncService
    @State private var asking = false
    @State private var wipe = false
    @State private var wipeConfirm = false

    var body: some View {
        Section {
            if asking {
                Toggle("sync.stop.wipe", isOn: $wipe).accessibilityIdentifier("sync.stop.wipe")
                if wipe { Text("sync.stop.wipeWarning").font(.footnote).foregroundStyle(.red) }
                Button(wipe ? "sync.stop.wipeButton" : "sync.stop.confirm", role: .destructive) {
                    if wipe { wipeConfirm = true } else { Task { _ = await sync.stop(wipeServer: false); asking = false } }
                }
                .accessibilityIdentifier("sync.stop.confirm")
                Button("sync.cancel") { asking = false; wipe = false }
            } else {
                Button("sync.stop.button", role: .destructive) { asking = true }
                    .accessibilityIdentifier("sync.stop")
            }
        } header: {
            Text("sync.stop.title")
        } footer: {
            Text("sync.stop.description")
        }
        .confirmationDialog("sync.stop.wipeWarning", isPresented: $wipeConfirm, titleVisibility: .visible) {
            Button("sync.stop.wipeConfirm", role: .destructive) {
                Task {
                    if await sync.stop(wipeServer: true) { asking = false; wipe = false }
                }
            }
        }
    }
}

private struct AdvancedSection: View {
    let sync: SyncService

    var body: some View {
        Section {
            Toggle("sync.advanced.insecure", isOn: Binding(get: { sync.config.allowInsecureHttp }, set: { sync.setAllowInsecureHttp($0) }))
            Text("sync.advanced.insecureWarning").font(.footnote).foregroundStyle(.secondary)
            Text("sync.advanced.ats").font(.footnote).foregroundStyle(.secondary)
        } header: {
            Text("sync.advanced.title")
        }
    }
}

private struct DiagnosticsSection: View {
    let sync: SyncService

    var body: some View {
        Section {
            DisclosureGroup("sync.diagnostics.title") {
                if let r = sync.lastReport {
                    Text(verbatim: Self.report(r)).font(.caption.monospaced())
                }
                if let s = sync.status {
                    Text(verbatim: "cursor \(s.cursor) · push \(s.pendingPush) · pull \(s.pendingPull)").font(.caption.monospaced())
                    Text(verbatim: "device \(s.device.prefix(8)) · space \(s.space.prefix(8))").font(.caption.monospaced())
                }
                if let s = sync.serverStatus {
                    Text(verbatim: "server: head \(s.head) · records \(s.records) · bytes \(s.bytes) · devices \(s.devices)").font(.caption.monospaced())
                }
                if !sync.recentErrors.isEmpty {
                    Text("sync.diagnostics.recentErrors").font(.caption)
                    ForEach(Array(sync.recentErrors.enumerated()), id: \.offset) { _, e in
                        Text(verbatim: "\(e.code): \(e.detail ?? "")").font(.caption2.monospaced()).foregroundStyle(.secondary)
                    }
                }
                Button("sync.devices.refresh") { Task { await sync.loadServerStatus(); await sync.refreshStatus() } }
            }
        }
    }

    static func report(_ r: SyncReport) -> String {
        "pulled \(r.pulled) · applied \(r.applied) · pushed \(r.pushed) · failed \(r.failed) · quarantined \(r.quarantined) · "
            + "deferred \(r.deferred) · rejected \(r.rejected) · tooLarge \(r.tooLarge) · ↑\(r.bytesUp)B ↓\(r.bytesDown)B"
    }
}
