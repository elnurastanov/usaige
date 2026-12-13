import SwiftUI

enum UsageFormat {
    /// Footer text: "Usage updated 2 minutes ago · refreshes every 5 min".
    static func lastUpdated(_ date: Date?, connected: Bool, now: Date = .now) -> String {
        guard connected else { return "Connect a provider to see its usage." }
        guard let date else { return "Not updated yet · refreshes every 5 min" }
        let ago = now.timeIntervalSince(date) < 60 ? "just now" : date.formatted(.relative(presentation: .named))
        return "Usage updated \(ago) · refreshes every 5 min"
    }

    static func percent(_ value: Double) -> String {
        value < 10 && value.rounded() != value ? String(format: "%.1f%%", value) : "\(Int(value.rounded()))%"
    }

    static func amount(_ value: Double, unit: StoredUnit) -> String {
        switch unit {
        case .cents: dollars(value / 100)
        case .requests: "\(Int(value.rounded()))"
        case .percent: percent(value)
        }
    }

    static func dollars(_ value: Double) -> String {
        value.formatted(.currency(code: "USD").precision(.fractionLength(value >= 100 ? 0 : 2)))
    }

    /// "4h 12m", "2d 5h", "now".
    static func countdown(to date: Date, from now: Date = .now) -> String {
        let seconds = Int(date.timeIntervalSince(now))
        if seconds <= 0 { return "now" }
        let days = seconds / 86_400, hours = (seconds % 86_400) / 3_600, minutes = (seconds % 3_600) / 60
        if days > 0 { return "\(days)d \(hours)h" }
        if hours > 0 { return "\(hours)h \(minutes)m" }
        return "\(max(minutes, 1))m"
    }

    static func detail(for meter: StoredMeter, now: Date = .now) -> String {
        var parts: [String] = []
        if let used = meter.used, meter.unit != .percent {
            if let limit = meter.limit {
                parts.append("\(amount(used, unit: meter.unit)) of \(amount(limit, unit: meter.unit))")
            } else {
                parts.append("\(amount(used, unit: meter.unit)) used")
            }
        }
        if let reset = meter.resetsAt {
            parts.append("resets in \(countdown(to: reset, from: now))")
        }
        return parts.joined(separator: " · ")
    }
}

extension Color {
    /// The provider's colour, red once a limit is almost used up (≥ 90 %).
    static func usage(_ percent: Double?, tint: Color) -> Color {
        guard let percent else { return .secondary }
        return percent >= 90 ? .red : tint
    }
}

/// A thin capsule bar, 0–100%.
struct UsageBar: View {
    var percent: Double?
    var tint: Color
    var height: CGFloat = 6

    var body: some View {
        GeometryReader { geo in
            ZStack(alignment: .leading) {
                Capsule().fill(.quaternary)
                if let percent {
                    Capsule()
                        .fill(Color.usage(percent, tint: tint))
                        .frame(width: max(height, geo.size.width * min(max(percent, 0), 100) / 100))
                }
            }
        }
        .frame(height: height)
        .accessibilityValue(percent.map { UsageFormat.percent($0) } ?? "no limit")
    }
}

/// One meter: label, percent, bar and a detail line.
struct MeterRow: View {
    var meter: StoredMeter
    var tint: Color
    var compact = false

    var body: some View {
        VStack(alignment: .leading, spacing: compact ? 2 : 4) {
            HStack(alignment: .firstTextBaseline) {
                Text(meter.label)
                    .font(compact ? .caption : .callout)
                    .lineLimit(1)
                Spacer(minLength: 4)
                Text(meter.usedPercent.map { UsageFormat.percent($0) } ?? (meter.used.map { UsageFormat.amount($0, unit: meter.unit) } ?? "–"))
                    .font((compact ? Font.caption : .callout).monospacedDigit().weight(.semibold))
                    .foregroundStyle(Color.usage(meter.usedPercent, tint: tint))
            }
            if meter.usedPercent != nil {
                UsageBar(percent: meter.usedPercent, tint: tint, height: compact ? 4 : 6)
            }
            let detail = UsageFormat.detail(for: meter)
            if !detail.isEmpty, !compact {
                Text(detail)
                    .font(.caption)
                    .foregroundStyle(.secondary)
                    .lineLimit(1)
            }
        }
    }
}

/// Provider name with plan, used as a section header in the menu and the widget.
struct ProviderHeader: View {
    var usage: StoredProviderUsage
    var compact = false

    var body: some View {
        HStack(spacing: 6) {
            ProviderIcon(provider: usage.provider, size: compact ? 11 : 14)
                .foregroundStyle(usage.provider.brandColor)
            Text(usage.provider.displayName)
                .font((compact ? Font.caption : .headline).weight(.semibold))
            if let plan = usage.plan {
                Text(plan)
                    .font(.caption2.weight(.medium))
                    .padding(.horizontal, 5)
                    .padding(.vertical, 1)
                    .background(.quaternary, in: Capsule())
            }
            Spacer(minLength: 0)
        }
    }
}

/// The provider's logo, tinted with the current foreground style.
struct ProviderIcon: View {
    var provider: ProviderID
    var size: CGFloat = 16

    var body: some View {
        Image(provider.iconName)
            .renderingMode(.template)
            .resizable()
            .scaledToFit()
            .frame(width: size, height: size)
            .accessibilityLabel(provider.displayName)
    }
}

/// A circular gauge with the percent in the middle.
struct UsageRing: View {
    var percent: Double?
    var tint: Color
    var lineWidth: CGFloat = 6
    var fontSize: CGFloat = 15

    var body: some View {
        ZStack {
            Circle().stroke(tint.opacity(0.18), lineWidth: lineWidth)
            if let percent {
                Circle()
                    .trim(from: 0, to: min(max(percent, 0), 100) / 100)
                    .stroke(Color.usage(percent, tint: tint), style: StrokeStyle(lineWidth: lineWidth, lineCap: .round))
                    .rotationEffect(.degrees(-90))
            }
            Text(percent.map { UsageFormat.percent($0) } ?? "–")
                .font(.system(size: fontSize, weight: .bold, design: .rounded).monospacedDigit())
                .foregroundStyle(Color.usage(percent, tint: tint))
                .minimumScaleFactor(0.5)
                .lineLimit(1)
                .padding(lineWidth)
        }
        .padding(lineWidth / 2)
        .accessibilityElement(children: .ignore)
        .accessibilityValue(percent.map { UsageFormat.percent($0) } ?? "no data")
    }
}

/// The favorite provider's primary meter as a big ring with its label and reset time.
struct PrimaryMeterView: View {
    var usage: StoredProviderUsage
    var ringSize: CGFloat = 64
    var now: Date = .now

    var body: some View {
        if let meter = usage.primaryMeter {
            HStack(spacing: 12) {
                UsageRing(percent: meter.usedPercent, tint: usage.provider.brandColor,
                          lineWidth: ringSize / 10, fontSize: ringSize / 4.2)
                    .frame(width: ringSize, height: ringSize)
                VStack(alignment: .leading, spacing: 2) {
                    Text(meter.label).font(.callout.weight(.semibold)).lineLimit(1)
                    if let used = meter.used, let limit = meter.limit, meter.unit != .percent {
                        Text("\(UsageFormat.amount(used, unit: meter.unit)) of \(UsageFormat.amount(limit, unit: meter.unit))")
                            .font(.caption).foregroundStyle(.secondary).lineLimit(1)
                    }
                    if let reset = meter.resetsAt {
                        Text("resets in \(UsageFormat.countdown(to: reset, from: now))")
                            .font(.caption).foregroundStyle(.secondary).lineLimit(1)
                    }
                }
            }
        }
    }
}
