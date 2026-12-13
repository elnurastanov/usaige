import SwiftUI

/// The dropdown under the menu bar icon: usage grouped by provider.
struct MenuBarView: View {
    @EnvironmentObject private var model: AppModel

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
                VStack(alignment: .leading, spacing: 14) {
                    ForEach(model.connectedFavoriteFirst) { state in
                        ProviderSection(state: state)
                    }
                }
                .padding(14)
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

private struct ProviderSection: View {
    var state: AppModel.ProviderState

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            if let usage = state.usage {
                ProviderHeader(usage: usage)
                ForEach(usage.meters) { MeterRow(meter: $0, tint: usage.provider.brandColor) }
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
