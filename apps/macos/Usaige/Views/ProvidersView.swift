import SwiftUI

/// The app's main page: the menu bar switch, then every provider with Connect / Disconnect.
struct ProvidersView: View {
    @EnvironmentObject private var model: AppModel
    @AppStorage(Settings.showInMenuBar) private var showInMenuBar = true

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            header
            Divider()
            VStack(alignment: .leading, spacing: 12) {
                HStack {
                    HStack(spacing: 8) {
                        Image(systemName: "menubar.rectangle")
                            .font(.title3)
                            .foregroundStyle(.secondary)
                        VStack(alignment: .leading, spacing: 1) {
                            Text("Show in menu bar")
                                .font(.callout)
                            Text("Icon shows your favorite provider's usage")
                                .font(.caption)
                                .foregroundStyle(.secondary)
                        }
                    }
                    Spacer()
                    Toggle("Show in menu bar", isOn: $showInMenuBar)
                        .labelsHidden()
                        .toggleStyle(.switch)
                        .controlSize(.mini)
                }
                .padding(.horizontal, 12)
                .padding(.vertical, 6)
                .background(.background.secondary, in: RoundedRectangle(cornerRadius: 8))
                .overlay(RoundedRectangle(cornerRadius: 8).strokeBorder(.separator))

                Text("Providers")
                    .font(.subheadline.weight(.semibold))
                    .foregroundStyle(.secondary)
                    .padding(.top, 6)
            }
            .padding([.horizontal, .top], 20)
            .padding(.bottom, 8)

            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    ForEach(model.states) { ProviderCard(state: $0) }
                }
                .padding([.horizontal, .bottom], 20)
                .padding(.top, 4)
            }
            .scrollBounceBehavior(.basedOnSize)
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
                Text("Your AI subscription limits in one place.")
                    .font(.callout)
                    .foregroundStyle(.secondary)
            }
            Spacer()
        }
        .padding(20)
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
                Text(state.id.displayName).font(.headline)
                if state.connected, let plan = state.usage?.plan {
                    Text(plan)
                        .font(.caption.weight(.semibold))
                        .foregroundStyle(brand)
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
                    .help(favorite ? "Favorite: shown in the menu bar and the small widget."
                                   : "Make favorite: show it in the menu bar and the small widget.")
                }
                Spacer()
                if collapsed, hasMeters, let percent = state.usage?.primaryMeter?.usedPercent {
                    Text(UsageFormat.percent(percent))
                        .font(.callout.weight(.semibold).monospacedDigit())
                        .foregroundStyle(Color.usage(percent, tint: brand))
                        .help("\(state.usage?.primaryMeter?.label ?? "Usage") — expand for details.")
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
                Label(error, systemImage: "exclamationmark.triangle.fill")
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
                            ForEach(others) { MeterRow(meter: $0, tint: brand) }
                        }
                    }
                }
            }
        }
        .padding(14)
        .background(.background.secondary, in: RoundedRectangle(cornerRadius: 12))
        .overlay(RoundedRectangle(cornerRadius: 12).strokeBorder(.separator))
    }

    @ViewBuilder private var actions: some View {
        if state.signingIn {
            HStack(spacing: 8) {
                ProgressView().controlSize(.small)
                Text("Finish in your browser…").font(.callout).foregroundStyle(.secondary)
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
            Button("Connect") { model.connect(state.id) }
                .help(state.id.connectHelp)
        }
    }
}

private extension ProviderID {
    var connectHelp: String {
        switch self {
        case .anthropic: "Read Claude limits from your Claude Code. If Claude Code isn't signed in, its own sign-in opens in your browser."
        case .cursor: "Sign in to Cursor in your browser. Usaige gets its own API key, shown in your Cursor dashboard."
        }
    }

    var disconnectHelp: String {
        switch self {
        case .anthropic: "Stop showing Claude usage. Claude Code stays signed in."
        case .cursor: "Forget Usaige's Cursor key on this Mac. Delete it in the Cursor dashboard to revoke it now."
        }
    }
}
