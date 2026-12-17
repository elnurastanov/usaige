import SwiftUI
import WidgetKit

/// Reads the usage file the app writes. The app refreshes every 5 minutes and asks WidgetKit to reload;
/// the timeline below is only a fallback.
struct UsageEntry: TimelineEntry {
    var date: Date
    var payload: UsagePayload
    /// Set when the usage file exists but couldn't be read.
    var problem: String?
}

struct UsageTimelineProvider: TimelineProvider {
    func placeholder(in context: Context) -> UsageEntry {
        UsageEntry(date: .now, payload: .preview)
    }

    func getSnapshot(in context: Context, completion: @escaping (UsageEntry) -> Void) {
        var entry = Self.current()
        if context.isPreview && entry.payload.providers.isEmpty { entry.payload = .preview }
        completion(entry)
    }

    func getTimeline(in context: Context, completion: @escaping (Timeline<UsageEntry>) -> Void) {
        completion(Timeline(entries: [Self.current()], policy: .after(.now.addingTimeInterval(15 * 60))))
    }

    static func current() -> UsageEntry {
        do {
            return UsageEntry(date: .now, payload: try SharedStore.loadChecked())
        } catch {
            return UsageEntry(date: .now, payload: .empty, problem: "Can't read Usaige's usage data.")
        }
    }
}

struct UsageWidgetView: View {
    @Environment(\.widgetFamily) private var family
    var entry: UsageEntry

    private var providers: [StoredProviderUsage] { entry.payload.providers }

    var body: some View {
        if providers.isEmpty {
            VStack(spacing: 6) {
                Image(systemName: entry.problem == nil ? "gauge.with.dots.needle.50percent" : "exclamationmark.triangle")
                    .font(.title2).foregroundStyle(.secondary)
                Text(entry.problem ?? "Open Usaige and connect a provider.")
                    .font(.caption)
                    .multilineTextAlignment(.center)
                    .foregroundStyle(.secondary)
            }
        } else if family == .systemSmall, let usage = entry.payload.favoriteUsage {
            small(usage)
        } else {
            grid
        }
    }

    /// Small: the favorite provider only — big ring for its main limit, then the next one.
    private func small(_ usage: StoredProviderUsage) -> some View {
        let brand = usage.provider.brandColor
        let primary = usage.primaryMeter
        return VStack(alignment: .leading, spacing: 8) {
            ProviderHeader(usage: usage, compact: true)
            if let primary {
                HStack(spacing: 10) {
                    UsageRing(percent: primary.usedPercent, tint: brand, lineWidth: 6, fontSize: 15,
                              text: UsageFormat.showsAmount(primary, provider: usage.provider)
                                  ? primary.used.map { UsageFormat.shortDollars(cents: $0) } : nil)
                        .frame(width: 62, height: 62)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(primary.label).font(.caption.weight(.semibold)).lineLimit(2)
                        if let reset = primary.resetsAt {
                            Text("resets in \(UsageFormat.countdown(to: reset, from: entry.date))")
                                .font(.caption2).foregroundStyle(.secondary).lineLimit(2)
                        }
                    }
                }
            } else {
                Text("No limits reported.").font(.caption).foregroundStyle(.secondary)
            }
            Spacer(minLength: 0)
            if let next = usage.meters.first(where: { $0.id != primary?.id }) {
                MeterRow(meter: next, provider: usage.provider, tint: brand, compact: true)
            } else if usage.error != nil {
                Label("Needs attention", systemImage: "exclamationmark.triangle.fill")
                    .font(.caption2).foregroundStyle(.orange)
            }
        }
    }

    /// Medium/large: providers side by side (medium) or stacked (large).
    private var grid: some View {
        let layout = family == .systemMedium
            ? AnyLayout(HStackLayout(alignment: .top, spacing: 14))
            : AnyLayout(VStackLayout(alignment: .leading, spacing: 14))
        let meterCount = family == .systemMedium ? 3 : 5
        let fav = entry.payload.favoriteUsage?.provider
        let ordered = providers.filter { $0.provider == fav } + providers.filter { $0.provider != fav }
        return VStack(alignment: .leading, spacing: 8) {
            layout {
                ForEach(ordered.prefix(family == .systemMedium ? 2 : 4)) { usage in
                    VStack(alignment: .leading, spacing: 6) {
                        ProviderHeader(usage: usage, compact: true)
                        ForEach(usage.meters.prefix(meterCount)) { meter in
                            MeterRow(meter: meter, provider: usage.provider, tint: usage.provider.brandColor, compact: true)
                            if let reset = meter.resetsAt, family != .systemMedium {
                                Text("resets in \(UsageFormat.countdown(to: reset, from: entry.date))")
                                    .font(.caption2)
                                    .foregroundStyle(.secondary)
                            }
                        }
                        if usage.error != nil {
                            Label("Needs attention", systemImage: "exclamationmark.triangle.fill")
                                .font(.caption2)
                                .foregroundStyle(.orange)
                        }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
            }
            Spacer(minLength: 0)
            Text("Updated \(entry.payload.updatedAt.formatted(date: .omitted, time: .shortened))")
                .font(.caption2)
                .foregroundStyle(.tertiary)
        }
    }
}

struct UsaigeUsageWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "UsaigeUsage", provider: UsageTimelineProvider()) { entry in
            UsageWidgetView(entry: entry)
                .containerBackground(.background, for: .widget)
        }
        .configurationDisplayName("AI usage")
        .description("Small: your favorite provider. Medium and large: every connected provider.")
        .supportedFamilies([.systemSmall, .systemMedium, .systemLarge])
    }
}

@main
struct UsaigeWidgets: WidgetBundle {
    var body: some Widget {
        UsaigeUsageWidget()
    }
}

extension UsagePayload {
    static var preview: UsagePayload {
        let now = Date()
        return UsagePayload(updatedAt: now, providers: [
            StoredProviderUsage(provider: .anthropic, plan: "Max", account: nil, meters: [
                StoredMeter(id: "session", label: "Session (5h)", usedPercent: 42, used: nil, limit: nil, unit: .percent, resetsAt: now.addingTimeInterval(9_000)),
                StoredMeter(id: "weekly", label: "Weekly", usedPercent: 18, used: nil, limit: nil, unit: .percent, resetsAt: now.addingTimeInterval(300_000)),
            ], fetchedAt: now, error: nil),
            StoredProviderUsage(provider: .cursor, plan: "Pro", account: nil, meters: [
                StoredMeter(id: "plan", label: "Included usage", usedPercent: 63, used: 1_260, limit: 2_000, unit: .cents, resetsAt: now.addingTimeInterval(1_200_000)),
            ], fetchedAt: now, error: nil),
        ], favorite: .anthropic)
    }
}
