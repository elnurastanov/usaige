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
                appBox

                alertsBox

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
                        ForEach(model.states.filter { !$0.id.isPayAsYouGo }) { ProviderCard(state: $0).id($0.id) }
                        Text("Pay-as-you-go")
                            .font(.subheadline.weight(.semibold))
                            .foregroundStyle(.secondary)
                            .padding(.top, 8)
                        ForEach(model.states.filter { $0.id.isPayAsYouGo }) { ProviderCard(state: $0).id($0.id) }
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
            if let update = model.availableUpdate, let url = URL(string: update.url) {
                Link(destination: url) {
                    Label("Usaige \(update.version) is available", systemImage: "arrow.down.circle.fill")
                        .font(.callout.weight(.medium))
                }
                .buttonStyle(.borderedProminent)
                .controlSize(.small)
                .help("Opens the release page on GitHub. Download the new version there and replace this one.")
            }
        }
        .padding(20)
    }

    /// Menu bar, open at login and the update check.
    private var appBox: some View {
        VStack(spacing: 0) {
            settingRow(icon: "menubar.rectangle", title: "Show in menu bar", detail: "Icon shows your favorite provider's usage",
                       isOn: $showInMenuBar)
            Divider().padding(.leading, 12)
            settingRow(icon: "power", title: "Open at login", detail: loginDetail,
                       isOn: Binding(get: { loginItem != .off }, set: setLoginItem))
                .disabled(model.isDemo)
            Divider().padding(.leading, 12)
            settingRow(icon: "arrow.down.circle", title: "Check for updates", detail: "Once a day, from Usaige's GitHub releases",
                       isOn: Binding(get: { model.checkForUpdates }, set: { model.setCheckForUpdates($0) }))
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
        }
        .background(.background.secondary, in: RoundedRectangle(cornerRadius: 8))
        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(.separator))
        .onReceive(NotificationCenter.default.publisher(for: NSApplication.didBecomeActiveNotification)) { _ in
            loginItem = LoginItem.state
        }
    }

    private var loginDetail: String {
        loginItemError ?? "Starts in the background when you log in"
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

    /// The global alerts switch and the sound at 95 %. Each card has its own switch too.
    private var alertsBox: some View {
        VStack(spacing: 0) {
            settingRow(icon: "bell", title: "Usage alerts", detail: "All providers. Each card also has its own Alerts switch",
                       isOn: Binding(get: { model.alertsEnabled }, set: { model.setAlertsEnabled($0) }))
            Divider().padding(.leading, 12)
            settingRow(icon: "speaker.wave.2", title: "Sound at 95%", detail: "The 80% alert is always silent",
                       isOn: Binding(get: { model.alertSound }, set: { model.setAlertSound($0) }))
                .disabled(!model.alertsEnabled)
        }
        .background(.background.secondary, in: RoundedRectangle(cornerRadius: 8))
        .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(.separator))
    }

    private func settingRow(icon: String, title: String, detail: String, isOn: Binding<Bool>) -> some View {
        HStack {
            HStack(spacing: 8) {
                Image(systemName: icon).font(.title3).foregroundStyle(.secondary).frame(width: 22)
                VStack(alignment: .leading, spacing: 1) {
                    Text(title).font(.callout)
                    Text(detail).font(.caption).foregroundStyle(.secondary)
                }
            }
            Spacer()
            Toggle(title, isOn: isOn).labelsHidden().toggleStyle(.switch).controlSize(.mini)
        }
        .padding(.horizontal, 12)
        .padding(.vertical, 6)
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
    /// Collapsed cards hide their meters (errors stay visible). Remembered per provider.
    @AppStorage private var collapsed: Bool
    @State private var keySheet = false
    @State private var budgetSheet = false

    init(state: AppModel.ProviderState) {
        self.state = state
        _collapsed = AppStorage(wrappedValue: false, "collapsed.\(state.id.rawValue)")
    }

    private var brand: Color { state.id.brandColor }
    private var hasMeters: Bool { state.connected && state.usage?.primaryMeter != nil }

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 10) {
                ProviderIcon(provider: state.id, size: 20)
                    .foregroundStyle(brand)
                    .frame(width: 36, height: 36)
                    .background(brand.opacity(0.12), in: RoundedRectangle(cornerRadius: 8))
                Text(state.id.displayName).font(.headline).lineLimit(1).fixedSize()
                if state.connected, let plan = state.usage?.plan {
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
                if collapsed, hasMeters, let meter = state.usage?.primaryMeter {
                    Text(UsageFormat.value(of: meter, provider: state.id))
                        .font(.callout.weight(.semibold).monospacedDigit())
                        .foregroundStyle(meter.usedPercent == nil ? AnyShapeStyle(.primary) : AnyShapeStyle(Color.usage(meter.usedPercent, tint: brand)))
                        .lineLimit(1).fixedSize()
                        .help("\(meter.label) — expand for details.")
                }
                if state.connected {
                    Toggle(isOn: Binding(get: { model.providerAlerts[state.id] != false },
                                         set: { model.setProviderAlerts(state.id, $0) })) {
                        Label("Alerts", systemImage: "bell").font(.caption).foregroundStyle(.secondary).fixedSize()
                    }
                    .toggleStyle(.switch)
                    .controlSize(.mini)
                    .disabled(!model.alertsEnabled)
                    .help(model.alertsEnabled ? "Alerts for \(state.id.displayName) at 80% and 95%."
                                              : "Usage alerts are off for all providers.")
                }
                actions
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
                    .accessibilityLabel(collapsed ? "Expand \(state.id.displayName)" : "Collapse \(state.id.displayName)")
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
                    PrimaryMeterView(usage: usage, ringSize: 72)
                        .frame(minWidth: 190, alignment: .leading)
                    let others = usage.meters.filter { $0.id != primary.id }
                    if !others.isEmpty {
                        VStack(spacing: 10) {
                            ForEach(others) { MeterRow(meter: $0, provider: state.id, tint: brand) }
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
                if state.id.hasBudget {
                    HStack {
                        Text(budgetLine).font(.caption).foregroundStyle(.secondary)
                        Spacer()
                        Button("Edit budget") { budgetSheet = true }.controlSize(.small)
                    }
                }
            }
        }
        .padding(14)
        .background(.background.secondary, in: RoundedRectangle(cornerRadius: 12))
        .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(.separator))
        .sheet(isPresented: $keySheet) { KeySheet(id: state.id) }
        .sheet(isPresented: $budgetSheet) { BudgetSheet(id: state.id) }
    }

    /// "80% alert sent at 10:42. Next alert at 95%."
    private var alertNote: String? {
        guard let last = model.lastAlerts[state.id], model.alertsOn(state.id) else { return nil }
        let time = last.at.formatted(date: .omitted, time: .shortened)
        return last.level >= 95 ? "95% alert sent at \(time)." : "80% alert sent at \(time). Next alert at 95%."
    }

    private var budgetLine: String {
        let lag = state.id == .copilot ? "" : " Data runs a few minutes behind."
        if state.usage?.primaryMeter?.limit == nil {
            return state.id == .copilot ? "Set your plan's monthly AI credits to see the share used and get alerts."
                                        : "No budget: dollars spent only, no alerts.\(lag)"
        }
        return state.id == .copilot ? "Allowance is yours, set in Usaige. 1 AI credit = 1¢."
                                    : "Budget is yours, set in Usaige.\(lag)"
    }

    @ViewBuilder private var actions: some View {
        if state.signingIn {
            HStack(spacing: 8) {
                ProgressView().controlSize(.small)
                Text(state.id == .gemini ? "Checking…" : "Finish in your browser…").font(.callout).foregroundStyle(.secondary)
                Button("Cancel") { model.cancelSignIn(state.id) }
            }
        } else if state.connected {
            HStack(spacing: 8) {
                if state.busy { ProgressView().controlSize(.small) }
                Button("Disconnect") { model.disconnect(state.id) }
                    .buttonStyle(.borderedProminent)
                    .tint(.red)
                    .help(state.id.disconnectHelp)
            }
        } else {
            Button("Connect") {
                if state.id.usesPastedKey { keySheet = true } else { model.connect(state.id) }
            }
            .help(state.id.connectHelp)
        }
    }
}

/// What a pasted-key provider asks for.
private struct KeyCopy {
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
    var id: ProviderID
    @State private var key = ""
    @State private var budget = ""
    @State private var error: String?
    @State private var working = false

    var body: some View {
        let copy = KeyCopy.of(id)
        VStack(alignment: .leading, spacing: 16) {
            HStack(spacing: 10) {
                ProviderIcon(provider: id, size: 20)
                    .foregroundStyle(id.brandColor)
                    .frame(width: 36, height: 36)
                    .background(id.brandColor.opacity(0.12), in: RoundedRectangle(cornerRadius: 8))
                Text(copy.title).font(.title3.weight(.semibold))
            }
            Text(copy.intro).fixedSize(horizontal: false, vertical: true)
            VStack(alignment: .leading, spacing: 6) {
                Text(copy.field).fontWeight(.semibold)
                SecureField(copy.placeholder, text: $key).textFieldStyle(.roundedBorder)
                Text("Kept in your Keychain on this Mac and sent only to \(id.host).").font(.caption).foregroundStyle(.secondary)
            }
            if let title = copy.budgetTitle {
                VStack(alignment: .leading, spacing: 6) {
                    HStack(spacing: 4) {
                        Text(title).fontWeight(.semibold)
                        if id != .copilot { Text("(optional)").foregroundStyle(.secondary) }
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
    var id: ProviderID
    @State private var budget = ""

    var body: some View {
        let copy = KeyCopy.of(id)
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

private extension ProviderID {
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
