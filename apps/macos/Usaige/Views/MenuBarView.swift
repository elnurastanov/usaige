import SwiftUI

/// The dropdown under the menu bar icon: usage grouped by provider.
struct MenuBarView: View {
    @EnvironmentObject private var model: AppModel
    /// Opens the window at a provider's card (a click on a one-line row).
    var openProvider: (ProviderID) -> Void = { _ in }

    /// At most 520 pt or 70 % of the screen; past that only the list scrolls.
    private var maxListHeight: CGFloat {
        let screen = NSScreen.main?.visibleFrame.height ?? 900
        return min(520, screen * 0.7) - 90
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            HStack {
                Text(AttributedString.brand).font(.headline)
                Spacer()
                Button {
                    Task { await model.refreshAll() }
                } label: {
                    if model.isRefreshing {
                        ProgressView().controlSize(.small)
                    } else {
                        Image(systemName: "arrow.clockwise")
                    }
                }
                .buttonStyle(.borderless)
                .help("Fetch the latest usage now (it also refreshes every 5 minutes).")
                .disabled(model.isRefreshing || model.connectedProviders.isEmpty)
            }
            .padding(.horizontal, 14)
            .padding(.top, 12)
            .padding(.bottom, 8)

            Divider()

            if model.connectedProviders.isEmpty {
                VStack(alignment: .leading, spacing: 6) {
                    Text("No providers connected").font(.callout.weight(.medium))
                    Text("Right-click the menu bar icon, choose Open Usaige, then click Connect next to a provider.")
                        .font(.caption)
                        .foregroundStyle(.secondary)
                }
                .padding(14)
            } else {
                ScrollView {
                    VStack(alignment: .leading, spacing: 0) {
                        // The favorite shows every meter; the others get one line each.
                        ForEach(Array(model.connectedFavoriteFirst.enumerated()), id: \.element.id) { index, state in
                            if index == 0 {
                                ProviderSection(state: state, alert: model.alertsOn(state.id) ? model.lastAlerts[state.id]?.level : nil)
                                    .padding(.bottom, 10)
                            } else {
                                CompactRow(state: state) { openProvider(state.id) }
                            }
                        }
                    }
                    .padding(.horizontal, 14)
                    .padding(.vertical, 12)
                }
                .scrollBounceBehavior(.basedOnSize)
                .frame(maxHeight: maxListHeight)
                .fixedSize(horizontal: false, vertical: true)
            }

            if let last = model.lastRefresh, !model.connectedProviders.isEmpty {
                Divider()
                Text("Usage updated \(last.formatted(date: .omitted, time: .shortened))")
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .padding(.horizontal, 14)
                    .padding(.vertical, 10)
            }
        }
        .frame(width: 320)
        .fixedSize(horizontal: false, vertical: true)
    }
}

/// One line for a provider that isn't the favorite: logo, name, a bar and the value of the meter closest to its
/// limit, with that meter's name when it isn't the provider's usual one.
private struct CompactRow: View {
    var state: AppModel.ProviderState
    var open: () -> Void

    var body: some View {
        let meter = state.usage?.closestToLimit
        let unusual = meter != nil && meter?.id != state.usage?.primaryMeter?.id
        Button(action: open) {
            VStack(spacing: 0) {
                Divider()
                HStack(spacing: 8) {
                    ProviderIcon(provider: state.id, size: 14).foregroundStyle(state.id.brandColor)
                    VStack(alignment: .leading, spacing: 0) {
                        Text(state.id.displayName).lineLimit(1)
                        if unusual, let meter {
                            Text(meter.label).font(.caption2).foregroundStyle(.secondary).lineLimit(1)
                        }
                    }
                    .frame(width: 92, alignment: .leading)
                    if state.error != nil && meter == nil {
                        Label("Needs attention", systemImage: "exclamationmark.triangle.fill")
                            .font(.caption).foregroundStyle(.orange)
                        Spacer()
                    } else {
                        UsageBar(percent: meter?.usedPercent, tint: state.id.brandColor, height: 5)
                        Text(meter.map { UsageFormat.value(of: $0, provider: state.id) } ?? "–")
                            .font(.callout.weight(.semibold).monospacedDigit())
                            .foregroundStyle(meter?.usedPercent == nil ? AnyShapeStyle(.primary)
                                             : AnyShapeStyle(Color.usage(meter?.usedPercent, tint: state.id.brandColor)))
                            .lineLimit(1)
                            .fixedSize()
                            .frame(minWidth: 62, alignment: .trailing)
                    }
                    if state.error != nil, meter != nil {
                        Image(systemName: "exclamationmark.triangle.fill").font(.caption).foregroundStyle(.orange)
                            .help(state.error ?? "")
                    }
                }
                .padding(.vertical, 7)
            }
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .help("Open \(state.id.displayName) in Usaige")
    }
}

private struct ProviderSection: View {
    var state: AppModel.ProviderState
    /// The level of the latest alert in this window, if any.
    var alert: UInt8?

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let usage = state.usage {
                HStack(spacing: 6) {
                    ProviderHeader(usage: usage, fillsWidth: false)
                    Image(systemName: "star.fill").font(.caption2).foregroundStyle(usage.provider.brandColor)
                        .accessibilityLabel("Favorite")
                    Spacer(minLength: 0)
                    if let alert {
                        Text("\(alert)% alert sent").font(.caption2).foregroundStyle(Color.usageAmber).fixedSize()
                    }
                }
                ForEach(usage.meters) { MeterRow(meter: $0, provider: usage.provider, tint: usage.provider.brandColor) }
                if usage.meters.isEmpty {
                    Text("No limits reported for this plan.").font(.caption).foregroundStyle(.secondary)
                }
            } else {
                HStack(spacing: 6) {
                    ProviderIcon(provider: state.id, size: 14).foregroundStyle(state.id.brandColor)
                    Text(state.id.displayName).font(.headline)
                    Spacer()
                    if state.busy { ProgressView().controlSize(.small) }
                }
            }
            if let error = state.error {
                Label(error, systemImage: "exclamationmark.triangle.fill")
                    .font(.caption)
                    .foregroundStyle(.orange)
                    .fixedSize(horizontal: false, vertical: true)
            }
        }
    }
}
