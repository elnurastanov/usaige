import SwiftUI

/// The app's main page: the menu bar switch, then every provider with Connect / Disconnect.
struct ProvidersView: View {
    @EnvironmentObject private var model: AppModel
    @AppStorage(Settings.showInMenuBar) private var showInMenuBar = true
    @State private var loginItem = LoginItem.state
    @State private var loginItemError: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            header
            Divider()
            VStack(alignment: .leading, spacing: 12) {
                settingsBox

                Text("Subscriptions")
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .padding(.top, 6)
            }
            .padding([.horizontal, .top], 20)
            .padding(.bottom, 8)

            ScrollViewReader { scroller in
                ScrollView {
                    VStack(alignment: .leading, spacing: 12) {
                        ForEach(model.states.filter { !$0.provider.isPayAsYouGo }) { ProviderCard(state: $0).id($0.id) }
                        Text("Pay-as-you-go")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(.secondary)
                            .padding(.top, 8)
                        ForEach(model.states.filter { $0.provider.isPayAsYouGo }) { ProviderCard(state: $0).id($0.id) }
                    }
                    .padding([.horizontal, .bottom], 20)
                    .padding(.top, 4)
                }
                .scrollBounceBehavior(.basedOnSize)
                .onChange(of: model.focusedProvider) { _, id in
                    guard let id else { return }
                    withAnimation { scroller.scrollTo(id, anchor: .top) }
                    model.focusedProvider = nil
                }
            }
            Divider()
            footer
        }
        .frame(minWidth: 520, idealWidth: 560, minHeight: 440)
    }

    private var header: some View {
        HStack(spacing: 12) {
            // The app icon (the U progress bar), as macOS renders it.
            Image(nsImage: NSApp.applicationIconImage)
                .resizable()
                .interpolation(.high)
                .frame(width: 44, height: 44)
                .accessibilityHidden(true)
            VStack(alignment: .leading, spacing: 2) {
                Text(AttributedString.brand).font(.title2.weight(.bold))
                Text(model.isDemo ? "Demo: sample data, nothing is fetched." : "Your AI limits and spend in one place.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
            Spacer()
            if let copy = model.updateCopy {
                Button { model.runUpdate() } label: {
                    Text(copy.button).font(.callout.weight(.medium)).monospacedDigit()
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.small)
                .disabled(copy.action == nil)
            }
        }
        .padding(20)
    }

    /// Two columns, one line per setting (what each does is in its tooltip); the update check has a row of its own.
    /// Alerts: the global switch and the sound at 95 %. Each card has its own switch too.
    private var settingsBox: some View {
        VStack(spacing: 0) {
            settingPair {
                settingCell(icon: "menubar.rectangle", title: "Show in menu bar",
                            help: "Icon shows your favorite provider's usage", isOn: $showInMenuBar)
            } _: {
                settingCell(icon: "bell", title: "Usage alerts",
                            help: "All providers. Each card also has its own Alerts switch",
                            isOn: Binding(get: { model.alertsEnabled }, set: { model.setAlertsEnabled($0) }))
            }
            Divider()
            settingPair {
                settingCell(icon: "power", title: "Open at login", help: "Starts in the background when you log in",
                            isOn: Binding(get: { loginItem != .off }, set: setLoginItem))
                    .disabled(model.isDemo)
            } _: {
                settingCell(icon: "speaker.wave.2", title: "Sound at 95%", help: "The 80% alert is always silent",
                            isOn: Binding(get: { model.alertSound }, set: { model.setAlertSound($0) }))
                    .disabled(!model.alertsEnabled)
            }
            Divider()
            updateRow
            if loginItem == .needsApproval {
                HStack {
                    Text("Usaige is switched off in System Settings → Login Items.")
                        .font(.caption).foregroundStyle(Color.usageAmber)
                    Spacer()
                    Button("Open Login Items") { LoginItem.openSystemSettings() }.controlSize(.small)
                }
                .padding(.horizontal, 12)
                .padding(.bottom, 8)
            }
            if let loginItemError {
                Text(loginItemError)
                    .font(.caption).foregroundStyle(Color.usageAmber)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(.horizontal, 12)
                    .padding(.bottom, 8)
            }
        }
        .background(.background.secondary, in: RoundedRectangle(cornerRadius: 8))
        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(.separator))
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            loginItem = LoginItem.state
        }
    }

    private func settingPair<Left: View, Right: View>(@ViewBuilder _ left: () -> Left,
                                                      @ViewBuilder _ right: () -> Right) -> some View {
        HStack(spacing: 0) {
            left()
            Divider()
            right()
        }
        .fixedSize(horizontal: false, vertical: true)
    }

    private func settingCell(icon: String, title: String, help: String, isOn: Binding<Bool>) -> some View {
        HStack(spacing: 8) {
            settingIcon(icon)
            Text(title).font(.callout).lineLimit(1)
            Spacer(minLength: 4)
            settingSwitch(title, isOn: isOn)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
        .frame(maxWidth: .infinity)
        .contentShape(Rectangle())
        .help(help)
    }

    private func settingIcon(_ name: String) -> some View {
        Image(systemName: name).foregroundStyle(.secondary).frame(width: 18)
    }

    private func settingSwitch(_ title: String, isOn: Binding<Bool>) -> some View {
        Toggle(title, isOn: isOn).labelsHidden().toggleStyle(.switch).controlSize(.mini)
    }

    /// The hourly check's switch, its last result and "Check now".
    private var updateRow: some View {
        HStack(spacing: 8) {
            settingIcon("arrow.down.circle")
            // "12 minutes ago" moves on its own.
            TimelineView(.periodic(from: .now, by: 30)) { _ in
                let title = Text("Check for updates").font(.callout)
                let line = updateLine
                let status = HStack(spacing: 3) {
                    Text(line.link == nil ? line.text : line.text + " ·")
                        .foregroundStyle(line.isError ? AnyShapeStyle(Color.usageAmber) : AnyShapeStyle(.secondary))
                    if let link = line.link, let update = model.availableUpdate ?? model.completedUpdate {
                        Button(link) { model.openReleasePage(update) }
                            .buttonStyle(.link)
                            .help("Opens the release page on GitHub.")
                    }
                }
                .font(.caption)
                // The status goes under the title when it doesn't fit next to it.
                ViewThatFits(in: .horizontal) {
                    HStack(alignment: .firstTextBaseline, spacing: 8) { title; status }.lineLimit(1)
                    VStack(alignment: .leading, spacing: 1) { title; status }
                }
            }
            Spacer(minLength: 4)
            Button {
                if isDownloading { model.cancelUpdate() } else { Task { await model.checkForUpdate(manual: true) } }
            } label: {
                if isDownloading {
                    Text("Cancel")
                } else if model.isCheckingForUpdate {
                    HStack(spacing: 5) {
                        ProgressView().controlSize(.mini)
                        Text("Checking")
                    }
                } else {
                    Text("Check now")
                }
            }
            .controlSize(.small)
            .disabled(model.isCheckingForUpdate || model.isDemo || model.updateStage == .installing)
            .help(isDownloading ? "Stop the download." : "Ask GitHub now whether a newer Usaige is out.")
            settingSwitch("Check for updates",
                          isOn: Binding(get: { model.checkForUpdates }, set: { model.setCheckForUpdates($0) }))
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
        .contentShape(Rectangle())
        .help("Checks every hour, from Usaige's GitHub releases")
    }

    private var isDownloading: Bool {
        if case .downloading = model.updateStage { true } else { false }
    }

    /// The text next to "Check for updates", with a link to the release page after it.
    private var updateLine: (text: String, link: String?, isError: Bool) {
        if !model.isCheckingForUpdate {
            // A failed check hides neither an update that is on its way nor the button to get it.
            let fresh = model.updateStage == .available || model.updateStage == .page
            if let copy = model.updateCopy, model.updateProblem == nil || !fresh {
                return (copy.status, copy.link, copy.isError)
            }
            if let update = model.completedUpdate, model.updateProblem == nil {
                return ("Updated to \(update.version)", "What's new", false)
            }
        }
        return (checkStatus, nil, model.updateProblem != nil && !model.isCheckingForUpdate)
    }

    /// The result of the check while no newer release is known, and when the last check worked.
    private var checkStatus: String {
        let ago = model.lastUpdateCheck.map { UsageFormat.ago($0) }
        let last = ago.map { " · last checked \($0)" } ?? ""
        if model.isCheckingForUpdate { return "Asking GitHub for the latest release…" }
        if let problem = model.updateProblem { return problem + last }
        if !model.checkForUpdates, !model.lastCheckWasManual { return "Automatic checks are off" + last }
        guard let ago else { return "Checks every hour" }
        return "Up to date · checked \(ago)"
    }

    private func setLoginItem(_ on: Bool) {
        do {
            try LoginItem.set(on)
            loginItemError = nil
        } catch {
            loginItemError = error.localizedDescription
        }
        loginItem = LoginItem.state
    }

    /// When usage was last fetched, how often that happens on its own, and a button to fetch now.
    private var footer: some View {
        HStack {
            TimelineView(.periodic(from: .now, by: 30)) { _ in
                Text(UsageFormat.lastUpdated(model.lastRefresh, connected: !model.connectedProviders.isEmpty))
            }
            Spacer()
            Button {
                Task { await model.refreshAll() }
            } label: {
                if model.isRefreshing {
                    ProgressView().controlSize(.small)
                } else {
                    Label("Refresh now", systemImage: "arrow.clockwise")
                }
            }
            .help("Fetch the latest usage from every connected provider now.")
            .disabled(model.isRefreshing || model.connectedProviders.isEmpty)
        }
        .font(.callout)
        .foregroundStyle(.secondary)
        .padding(.horizontal, 20)
        .padding(.vertical, 12)
    }
}

enum Settings {
    static let showInMenuBar = "showInMenuBar"
}

extension AttributedString {
    /// "Usaige" with "ai" in the accent colour.
    static var brand: AttributedString {
        var us = AttributedString("Us"), ai = AttributedString("ai"), ge = AttributedString("ge")
        ai.foregroundColor = .accentColor
        us.append(ai)
        us.append(ge)
        return us
    }
}

private struct ProviderCard: View {
    @EnvironmentObject private var model: AppModel
    var state: AppModel.ProviderState
    /// Collapsed cards hide their meters (errors stay visible). Remembered per account.
    @AppStorage private var collapsed: Bool
    @State private var keySheet = false
    @State private var budgetSheet = false
    @State private var addSheet = false
    @State private var renameSheet = false
    @State private var removeSheet = false
    @State private var hoveredMeter: String?

    init(state: AppModel.ProviderState) {
        self.state = state
        _collapsed = AppStorage(wrappedValue: false, "collapsed.\(state.id.key)")
    }

    private var brand: Color { state.provider.brandColor }
    private var hasMeters: Bool { state.connected && state.usage?.primaryMeter != nil }
    /// Folded with a second limit named: the header drops the plan and the word "Alerts" to keep the name readable.
    private var isTight: Bool { collapsed && state.usage?.nearLimit != nil }
    /// A named pay-as-you-go account needs the room more than its kind of key ("Admin key").
    private var showsPlan: Bool { !isTight && !(state.name != nil && state.provider.isPayAsYouGo) }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: isTight ? 6 : 10) {
                ProviderIcon(provider: state.provider, size: 20)
                    .foregroundStyle(brand)
                    .frame(width: 36, height: 36)
                    .background(brand.opacity(0.12), in: RoundedRectangle(cornerRadius: 8))
                accountTitle
                if state.connected, showsPlan, let plan = state.usage?.plan {
                    Text(plan)
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(brand)
                        .lineLimit(1)
                        .fixedSize()
                        .padding(.horizontal, 6)
                        .padding(.vertical, 1)
                        .background(brand.opacity(0.12), in: Capsule())
                }
                if state.connected {
                    let favorite = model.isFavorite(state.id)
                    Button { model.setFavorite(state.id) } label: {
                        Image(systemName: favorite ? "star.fill" : "star")
                            .foregroundStyle(favorite ? AnyShapeStyle(brand) : AnyShapeStyle(.tertiary))
                    }
                    .buttonStyle(.borderless)
                    .help(favorite ? "Favorite: shown in the menu bar, the small widget and in full in the popover."
                                   : "Make favorite: show it in the menu bar, the small widget and in full in the popover.")
                }
                Spacer()
                if collapsed, let near = state.usage?.nearLimit {
                    // Short of room: "Session", not "Session (5h)".
                    let label = near.label.components(separatedBy: " (")[0]
                    Text("\(label) \(UsageFormat.value(of: near, provider: state.provider))")
                        .font(.caption.weight(.semibold).monospacedDigit())
                        .foregroundStyle(Color.usage(near.usedPercent, tint: brand))
                        .lineLimit(1)
                        .fixedSize()
                }
                if collapsed, hasMeters, let meter = state.usage?.primaryMeter {
                    Text(UsageFormat.value(of: meter, provider: state.provider))
                        .font(.callout.weight(.semibold).monospacedDigit())
                        .foregroundStyle(meter.usedPercent == nil ? AnyShapeStyle(.primary) : AnyShapeStyle(Color.usage(meter.usedPercent, tint: brand)))
                        .lineLimit(1).fixedSize()
                        .help("\(meter.label) — expand for details.")
                }
                if state.connected {
                    Toggle(isOn: Binding(get: { model.providerAlerts[state.id] != false },
                                         set: { model.setProviderAlerts(state.id, $0) })) {
                        Group {
                            if isTight { Image(systemName: "bell") } else { Label("Alerts", systemImage: "bell") }
                        }
                        .font(.caption).foregroundStyle(.secondary).fixedSize()
                        .accessibilityLabel("Alerts")
                    }
                    .toggleStyle(.switch)
                    .controlSize(.mini)
                    .disabled(!model.alertsEnabled)
                    .help(model.alertsEnabled ? "Alerts for \(state.title) at 80% and 95%."
                                              : "Usage alerts are off for all providers.")
                }
                actions.fixedSize()
                if hasMeters {
                    Button {
                        withAnimation(.snappy(duration: 0.2)) { collapsed.toggle() }
                    } label: {
                        Image(systemName: "chevron.down")
                            .rotationEffect(.degrees(collapsed ? -90 : 0))
                            .foregroundStyle(.secondary)
                            .frame(width: 20, height: 20)
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.borderless)
                    .help(collapsed ? "Show usage details" : "Hide usage details")
                    .accessibilityLabel(collapsed ? "Expand \(state.title)" : "Collapse \(state.title)")
                }
            }

            if let error = state.error {
                // With older usage still shown, say how old it is.
                let stale = state.usage?.fetchedAt.map { " Showing usage from \($0.formatted(date: .omitted, time: .shortened))." } ?? ""
                Label(error + stale, systemImage: "exclamationmark.triangle.fill")
                    .font(.caption)
                    .foregroundStyle(.orange)
                    .fixedSize(horizontal: false, vertical: true)
            }

            if !collapsed, state.connected, let usage = state.usage, let primary = usage.primaryMeter {
                Divider()
                HStack(alignment: .center, spacing: 20) {
                    PrimaryMeterView(usage: usage, ringSize: 72, clearChoice: { model.setMainMeter(state.id, nil) })
                        .frame(minWidth: 190, alignment: .leading)
                    let others = usage.meters.filter { $0.id != primary.id }
                    if !others.isEmpty {
                        VStack(spacing: 10) {
                            ForEach(others) { choosable($0) }
                        }
                    }
                }
                if let note = alertNote {
                    Label(note, systemImage: "bell")
                        .font(.caption)
                        .foregroundStyle(Color.usageAmber)
                        .padding(.horizontal, 8)
                        .padding(.vertical, 5)
                        .frame(maxWidth: .infinity, alignment: .leading)
                        .background(Color.usageAmber.opacity(0.08), in: RoundedRectangle(cornerRadius: 6))
                }
                if state.provider.hasBudget {
                    HStack {
                        Text(budgetLine).font(.caption).foregroundStyle(.secondary)
                        Spacer()
                        Button("Edit budget") { budgetSheet = true }.controlSize(.small)
                        addAccountButton
                    }
                } else if model.offersAnotherAccount(state.id) {
                    HStack {
                        Spacer()
                        addAccountButton
                    }
                }
            } else if !hasMeters, model.offersAnotherAccount(state.id) {
                HStack {
                    Spacer()
                    addAccountButton
                }
            }
        }
        .padding(14)
        .background(.background.secondary, in: RoundedRectangle(cornerRadius: 12))
        .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(.separator))
        .sheet(isPresented: $keySheet) { KeySheet(id: state.id) }
        .sheet(isPresented: $budgetSheet) { BudgetSheet(id: state.id) }
        .sheet(isPresented: $addSheet) { AddAccountSheet(provider: state.provider) }
        .sheet(isPresented: $renameSheet) { RenameSheet(id: state.id, name: state.name ?? "") }
        .sheet(isPresented: $removeSheet) { RemoveAccountSheet(state: state) }
    }

    /// The provider and, in grey, the account's name; a click renames it.
    @ViewBuilder private var accountTitle: some View {
        let title = AccountTitle(provider: state.provider, name: state.name).font(.headline).lineLimit(1)
        if providerAllowsAccounts(provider: state.provider.rawValue), state.connected || state.id.isAdded {
            Button { renameSheet = true } label: { title.truncationMode(.tail) }
                .buttonStyle(.plain)
                .help(state.name == nil ? "Name this account" : "Rename this account")
                .layoutPriority(1)
        } else {
            title.fixedSize()
        }
    }

    @ViewBuilder private var addAccountButton: some View {
        if model.offersAnotherAccount(state.id) {
            Button("Add account") { addSheet = true }
                .controlSize(.small)
                .help("Add another \(state.provider.displayName) account.")
        }
    }

    /// A limit under the ring: a click makes it the main metric.
    private func choosable(_ meter: StoredMeter) -> some View {
        Button { model.setMainMeter(state.id, meter.id) } label: {
            MeterRow(meter: meter, provider: state.provider, tint: brand)
                .padding(.horizontal, 8)
                .padding(.vertical, 5)
                .background(.quaternary.opacity(hoveredMeter == meter.id ? 0.6 : 0), in: RoundedRectangle(cornerRadius: 8))
                .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .padding(.horizontal, -8)
        .padding(.vertical, -5)
        .onHover { inside in
            if inside { hoveredMeter = meter.id } else if hoveredMeter == meter.id { hoveredMeter = nil }
        }
        .help("Make \(meter.label) the main metric.")
        .accessibilityHint("Makes it the main metric")
    }

    /// "80% alert sent at 10:42. Next alert at 95%."
    private var alertNote: String? {
        guard let last = model.lastAlerts[state.id], model.alertsOn(state.id) else { return nil }
        let time = last.at.formatted(date: .omitted, time: .shortened)
        return last.level >= 95 ? "95% alert sent at \(time)." : "80% alert sent at \(time). Next alert at 95%."
    }

    private var budgetLine: String {
        let lag = state.provider == .copilot ? "" : " Data runs a few minutes behind."
        if state.usage?.automaticMeter?.limit == nil {
            return state.provider == .copilot ? "Set your plan's monthly AI credits to see the share used and get alerts."
                                        : "No budget: dollars spent only, no alerts.\(lag)"
        }
        return state.provider == .copilot ? "Allowance is yours, set in Usaige. 1 AI credit = 1¢."
                                    : "Budget is yours, set in Usaige.\(lag)"
    }

    @ViewBuilder private var actions: some View {
        if state.signingIn {
            HStack(spacing: 8) {
                ProgressView().controlSize(.small)
                Text(state.provider == .gemini ? "Checking…" : "Finish in your browser…").font(.callout).foregroundStyle(.secondary)
                Button("Cancel") { model.cancelSignIn(state.id) }
            }
        } else if state.connected {
            HStack(spacing: 8) {
                if state.busy { ProgressView().controlSize(.small) }
                Button("Disconnect") { if state.id.isAdded { removeSheet = true } else { model.disconnect(state.id) } }
                    .buttonStyle(.borderedProminent)
                    .tint(.red)
                    .help(state.provider.disconnectHelp)
            }
        } else {
            HStack(spacing: 8) {
                // An added account the provider signed out: sign in again, or take the card away.
                if state.id.isAdded { Button("Remove") { removeSheet = true } }
                Button("Connect") {
                    if state.provider.usesPastedKey { keySheet = true } else { model.connect(state.id) }
                }
                .help(state.provider.connectHelp)
            }
        }
    }
}

/// What a pasted-key provider asks for.
struct KeyCopy {
    var title: String
    var intro: String
    var field: String
    var placeholder: String
    var budgetTitle: String?
    var budgetHint: String?
    var budgetDefault: String

    static func of(_ id: ProviderID) -> KeyCopy {
        switch id {
        case .claudeAPI:
            KeyCopy(title: "Connect Claude API", intro: "Paste an Admin key from Claude Console to see your API spend. Only an organization admin can create one.",
                    field: "Admin key", placeholder: "sk-ant-admin01-…", budgetTitle: "Monthly budget",
                    budgetHint: "Needed for the ring and for 80% / 95% alerts. Without it you see dollars spent only.", budgetDefault: "")
        case .openaiAPI:
            KeyCopy(title: "Connect OpenAI API", intro: "Paste an Admin key from your OpenAI organization settings to see your API spend. Only an organization owner can create one.",
                    field: "Admin key", placeholder: "sk-admin-…", budgetTitle: "Monthly budget",
                    budgetHint: "Needed for the ring and for 80% / 95% alerts. Without it you see dollars spent only.", budgetDefault: "")
        case .openrouter:
            KeyCopy(title: "Connect OpenRouter", intro: "Paste an OpenRouter API key. Its own credit limit, set on OpenRouter, becomes the meter. A free key works too.",
                    field: "API key", placeholder: "sk-or-v1-…", budgetTitle: nil, budgetHint: nil, budgetDefault: "")
        case .deepseek:
            KeyCopy(title: "Connect DeepSeek", intro: "Paste a DeepSeek API key to see your prepaid balance. Usaige only reads the balance with it.",
                    field: "API key", placeholder: "sk-…", budgetTitle: nil, budgetHint: nil, budgetDefault: "")
        case .xai:
            KeyCopy(title: "Connect xAI", intro: "Paste a management key from the xAI console (Settings → Management keys), scoped to your team with billing read access. A normal API key can't read billing.",
                    field: "Management key", placeholder: "xai-token-…", budgetTitle: nil, budgetHint: nil, budgetDefault: "")
        case .elevenlabs:
            KeyCopy(title: "Connect ElevenLabs", intro: "Paste an ElevenLabs API key to see your plan's credits. A restricted key needs the \"User → Read\" permission.",
                    field: "API key", placeholder: "sk_…", budgetTitle: nil, budgetHint: nil, budgetDefault: "")
        case .higgsfield:
            KeyCopy(title: "Connect Higgsfield", intro: "Paste a Higgsfield API key from cloud.higgsfield.ai as KEY_ID:KEY_SECRET to see this month's estimated API spend. App plan credits have no API and can't be shown.",
                    field: "API key", placeholder: "KEY_ID:KEY_SECRET", budgetTitle: "Monthly budget",
                    budgetHint: "Needed for the ring and for 80% / 95% alerts. Without it you see dollars spent only.", budgetDefault: "")
        case .copilot:
            KeyCopy(title: "Connect Copilot", intro: "Paste a GitHub fine-grained personal access token with the account permission \"Plan\" (read-only). Usaige reads this month's AI credits with it.",
                    field: "Fine-grained token", placeholder: "github_pat_…", budgetTitle: "Monthly AI credits included",
                    budgetHint: "Pro $15 · Pro+ $70 · Max $200 (1 AI credit = 1¢). GitHub's API doesn't report it.", budgetDefault: "15")
        default:
            KeyCopy(title: "Connect", intro: "", field: "Key", placeholder: "", budgetTitle: nil, budgetHint: nil, budgetDefault: "")
        }
    }
}

/// Paste a key (and optionally a budget). The key is checked by reading usage with it before it's kept.
private struct KeySheet: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.dismiss) private var dismiss
    var id: AccountID
    @State private var key = ""
    @State private var budget = ""
    @State private var error: String?
    @State private var working = false

    var body: some View {
        let copy = KeyCopy.of(id.provider)
        VStack(alignment: .leading, spacing: 16) {
            HStack(spacing: 10) {
                ProviderIcon(provider: id.provider, size: 20)
                    .foregroundStyle(id.provider.brandColor)
                    .frame(width: 36, height: 36)
                    .background(id.provider.brandColor.opacity(0.12), in: RoundedRectangle(cornerRadius: 8))
                Text(copy.title).font(.title3.weight(.semibold))
            }
            Text(copy.intro).fixedSize(horizontal: false, vertical: true)
            VStack(alignment: .leading, spacing: 6) {
                Text(copy.field).fontWeight(.semibold)
                SecureField(copy.placeholder, text: $key).textFieldStyle(.roundedBorder)
                Text("Kept in your Keychain on this Mac and sent only to \(id.provider.host).").font(.caption).foregroundStyle(.secondary)
            }
            if let title = copy.budgetTitle {
                VStack(alignment: .leading, spacing: 6) {
                    HStack(spacing: 4) {
                        Text(title).fontWeight(.semibold)
                        if id.provider != .copilot { Text("(optional)").foregroundStyle(.secondary) }
                    }
                    HStack(spacing: 6) {
                        Text("$").foregroundStyle(.secondary)
                        TextField("100", text: $budget).textFieldStyle(.roundedBorder).frame(width: 120)
                    }
                    if let hint = copy.budgetHint { Text(hint).font(.caption).foregroundStyle(.secondary) }
                }
            }
            if let error {
                Label(error, systemImage: "exclamationmark.triangle.fill")
                    .font(.caption).foregroundStyle(.orange).fixedSize(horizontal: false, vertical: true)
            }
            HStack {
                Spacer()
                Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
                Button {
                    connect()
                } label: {
                    if working { ProgressView().controlSize(.small) } else { Text("Connect") }
                }
                .keyboardShortcut(.defaultAction)
                .buttonStyle(.borderedProminent)
                .disabled(working || (key.trimmingCharacters(in: .whitespaces).isEmpty && !model.isDemo))
            }
        }
        .padding(22)
        .frame(width: 440)
        .onAppear { budget = model.budgets[id].map { String(format: "%g", $0 / 100) } ?? copy.budgetDefault }
    }

    private func connect() {
        working = true
        error = nil
        Task {
            do {
                try await model.connect(id, key: key, budgetDollars: Double(budget.replacingOccurrences(of: ",", with: ".")))
                dismiss()
            } catch {
                self.error = userMessage(error)
            }
            working = false
        }
    }
}

/// Changes the monthly budget (empty = none).
private struct BudgetSheet: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.dismiss) private var dismiss
    var id: AccountID
    @State private var budget = ""

    var body: some View {
        let copy = KeyCopy.of(id.provider)
        VStack(alignment: .leading, spacing: 14) {
            Text(copy.budgetTitle ?? "Monthly budget").font(.title3.weight(.semibold))
            HStack(spacing: 6) {
                Text("$").foregroundStyle(.secondary)
                TextField("none", text: $budget).textFieldStyle(.roundedBorder).frame(width: 120)
            }
            Text(copy.budgetHint ?? "").font(.caption).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
            HStack {
                Spacer()
                Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
                Button("Save") {
                    model.setBudget(id, dollars: Double(budget.replacingOccurrences(of: ",", with: ".")))
                    dismiss()
                }
                .keyboardShortcut(.defaultAction)
                .buttonStyle(.borderedProminent)
            }
        }
        .padding(22)
        .frame(width: 360)
        .onAppear { budget = model.budgets[id].map { String(format: "%g", $0 / 100) } ?? "" }
    }
}

extension ProviderID {
    /// Where a pasted key is sent (shown under the key field).
    var host: String {
        switch self {
        case .claudeAPI: "api.anthropic.com"
        case .openaiAPI: "api.openai.com"
        case .openrouter: "openrouter.ai"
        case .copilot: "api.github.com"
        case .deepseek: "api.deepseek.com"
        case .xai: "management-api.x.ai"
        case .elevenlabs: "api.elevenlabs.io"
        case .higgsfield: "api.higgsfield.ai"
        default: "the provider"
        }
    }

    var connectHelp: String {
        switch self {
        case .anthropic: "Read Claude limits from your Claude Code. If Claude Code isn't signed in, its own sign-in opens in your browser."
        case .cursor: "Sign in to Cursor in your browser. Usaige gets its own API key, shown in your Cursor dashboard."
        case .codex: "Read ChatGPT plan limits from your Codex CLI. If Codex isn't signed in, its own sign-in opens in your browser."
        case .gemini: "Read Google AI plan quotas from your Antigravity CLI (agy), signed in with Google."
        case .copilot: "Paste a GitHub fine-grained token with the \"Plan\" (read) permission."
        case .openrouter: "Paste an OpenRouter API key."
        case .claudeAPI: "Paste an Anthropic Admin key."
        case .openaiAPI: "Paste an OpenAI Admin key."
        case .deepseek: "Paste a DeepSeek API key."
        case .xai: "Paste an xAI management key."
        case .elevenlabs: "Paste an ElevenLabs API key."
        case .higgsfield: "Paste a Higgsfield API key."
        }
    }

    var disconnectHelp: String {
        switch self {
        case .anthropic: "Stop showing Claude usage. Claude Code stays signed in."
        case .cursor: "Forget Usaige's Cursor key on this Mac. Delete it in the Cursor dashboard to revoke it now."
        case .codex: "Stop showing Codex usage. Codex stays signed in."
        case .gemini: "Stop showing Gemini usage. Antigravity CLI stays signed in."
        default: "Forget the key on this Mac. It stays valid until you delete it at \(displayName)."
        }
    }
}
