import SwiftUI

enum UsageFormat {
    /// Footer text: "Usage updated 2 minutes ago · refreshes every 5 min".
    static func lastUpdated(_ date: Date?, connected: Bool, now: Date = .now) -> String {
        guard connected else { return "Connect a provider to see its usage." }
        guard let date else { return "Not updated yet · refreshes every 5 min" }
        return "Usage updated \(ago(date, now: now)) · refreshes every 5 min"
    }

    /// "just now", "2 minutes ago".
    static func ago(_ date: Date, now: Date = .now) -> String {
        now.timeIntervalSince(date) < 60 ? "just now" : date.formatted(.relative(presentation: .named))
    }

    static func percent(_ value: Double) -> String {
        value < 10 && value.rounded() != value ? String(format: "%.1f%%", value) : "\(Int(value.rounded()))%"
    }

    static func amount(_ value: Double, unit: StoredUnit) -> String {
        switch unit {
        case .cents, .balance: dollars(value / 100)
        case .requests: Int(value.rounded()).formatted()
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

    /// The meter's headline value: the percent of a plan limit ("34%"), money spent on pay-as-you-go
    /// ("$42.18"), or the amount when there is no percent.
    static func value(of meter: StoredMeter, provider: ProviderID) -> String {
        if let used = meter.used, meter.unit != .percent, provider.isPayAsYouGo || meter.usedPercent == nil {
            return amount(used, unit: meter.unit)
        }
        return meter.usedPercent.map { percent($0) } ?? "–"
    }

    /// Whether the headline value is money rather than a percent.
    static func showsAmount(_ meter: StoredMeter, provider: ProviderID) -> Bool {
        meter.used != nil && meter.unit != .percent && (provider.isPayAsYouGo || meter.usedPercent == nil)
    }

    /// Short money for a ring: "$42", "$1.2k".
    static func shortDollars(cents: Double) -> String {
        let d = cents / 100
        if d >= 10_000 { return "$\(Int((d / 1000).rounded()))k" }
        if d >= 1000 { return String(format: "$%.1fk", d / 1000) }
        if d >= 10 { return "$\(Int(d.rounded()))" }
        return String(format: "$%.2f", d)
    }

    static func detail(for meter: StoredMeter, now: Date = .now) -> String {
        var parts: [String] = []
        if let used = meter.used, meter.unit != .percent {
            if let limit = meter.limit {
                // The amount, not the percent: the percent is already the row's value ("$1,320 of $2,000").
                parts.append("\(amount(used, unit: meter.unit)) of \(amount(limit, unit: meter.unit))")
            } else if meter.unit == .balance {
                parts.append("\(amount(used, unit: meter.unit)) left")
            } else if meter.unit != .cents {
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
    /// Amber for meters at 80 % or more (matches the 80 % alert).
    static let usageAmber = Color(red: 0xC2 / 255, green: 0x58 / 255, blue: 0x0C / 255)

    /// The provider's colour, amber from 80 % and red from 95 % (the alert levels).
    static func usage(_ percent: Double?, tint: Color) -> Color {
        guard let percent else { return .secondary }
        if percent >= 95 { return .red }
        return percent >= 80 ? usageAmber : tint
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
    var provider: ProviderID
    var tint: Color
    var compact = false

    var body: some View {
        VStack(alignment: .leading, spacing: compact ? 2 : 4) {
            HStack(alignment: .firstTextBaseline) {
                Text(meter.label)
                    .font(compact ? .caption : .callout)
                    .lineLimit(1)
                Spacer(minLength: 4)
                Text(UsageFormat.value(of: meter, provider: provider))
                    .lineLimit(1)
                    .font((compact ? Font.caption : .callout).monospacedDigit().weight(.semibold))
                    .foregroundStyle(UsageFormat.showsAmount(meter, provider: provider) && meter.usedPercent == nil
                                     ? AnyShapeStyle(.primary) : AnyShapeStyle(Color.usage(meter.usedPercent, tint: tint)))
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
    var fillsWidth = true

    var body: some View {
        HStack(spacing: 6) {
            ProviderIcon(provider: usage.provider, size: compact ? 11 : 14)
                .foregroundStyle(usage.provider.brandColor)
            AccountTitle(provider: usage.provider, name: usage.name)
                .font((compact ? Font.caption : .headline).weight(.semibold))
                .lineLimit(1)
            if let plan = usage.plan {
                Text(plan)
                    .font(.caption2.weight(.medium))
                    .padding(.horizontal, 5)
                    .padding(.vertical, 1)
                    .background(.quaternary, in: Capsule())
            }
            if fillsWidth { Spacer(minLength: 0) }
        }
    }
}

/// "Claude", or "Claude Work" with the account's name in grey.
struct AccountTitle: View {
    var provider: ProviderID
    var name: String?

    var body: some View {
        if let name {
            Text("\(Text(provider.displayName)) \(Text(name).fontWeight(.regular).foregroundStyle(.secondary))")
        } else {
            Text(provider.displayName)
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
    /// Shown in the middle instead of the percent (spend: "$42").
    var text: String? = nil

    var body: some View {
        ZStack {
            Circle().stroke(tint.opacity(0.18), lineWidth: lineWidth)
            if let percent {
                Circle()
                    .trim(from: 0, to: min(max(percent, 0), 100) / 100)
                    .stroke(Color.usage(percent, tint: tint), style: StrokeStyle(lineWidth: lineWidth, lineCap: .round))
                    .rotationEffect(.degrees(-90))
            }
            Text(text ?? percent.map { UsageFormat.percent($0) } ?? "–")
                .font(.system(size: fontSize, weight: .bold, design: .rounded).monospacedDigit())
                .foregroundStyle(percent == nil && text != nil ? tint : Color.usage(percent, tint: tint))
                .minimumScaleFactor(0.5)
                .lineLimit(1)
                .padding(lineWidth)
        }
        .padding(lineWidth / 2)
        .accessibilityElement(children: .ignore)
        .accessibilityValue(text ?? percent.map { UsageFormat.percent($0) } ?? "no data")
    }
}

/// The favorite provider's primary meter as a big ring with its label and reset time.
struct PrimaryMeterView: View {
    var usage: StoredProviderUsage
    var ringSize: CGFloat = 64
    var now: Date = .now
    /// Back to Automatic; shown as "Main ×" while the user's own choice is in the ring.
    var clearChoice: (() -> Void)? = nil

    var body: some View {
        if let meter = usage.primaryMeter {
            HStack(spacing: 12) {
                UsageRing(percent: meter.usedPercent, tint: usage.provider.brandColor,
                          lineWidth: ringSize / 10, fontSize: ringSize / 4.2,
                          text: UsageFormat.showsAmount(meter, provider: usage.provider) ? meter.used.map { UsageFormat.shortDollars(cents: $0) } : nil)
                    .frame(width: ringSize, height: ringSize)
                VStack(alignment: .leading, spacing: 2) {
                    Text(meter.label).font(.callout.weight(.semibold)).lineLimit(1)
                    if let used = meter.used, meter.unit != .percent {
                        Text(meter.limit.map { "\(UsageFormat.amount(used, unit: meter.unit)) of \(UsageFormat.amount($0, unit: meter.unit))" }
                             ?? (meter.unit == .balance ? "\(UsageFormat.amount(used, unit: meter.unit)) left" : UsageFormat.amount(used, unit: meter.unit)))
                            .font(.caption).foregroundStyle(.secondary).lineLimit(1)
                    }
                    if let reset = meter.resetsAt {
                        Text("resets in \(UsageFormat.countdown(to: reset, from: now))")
                            .font(.caption).foregroundStyle(.secondary).lineLimit(1)
                    }
                    if usage.chosenMeter != nil, let clearChoice {
                        Button(action: clearChoice) {
                            HStack(spacing: 3) {
                                Text("Main")
                                Image(systemName: "xmark").font(.system(size: 7, weight: .bold))
                            }
                            .font(.caption2.weight(.semibold))
                            .padding(.horizontal, 7)
                            .padding(.vertical, 2)
                            .background(usage.provider.brandColor.opacity(0.12), in: Capsule())
                            .contentShape(Capsule())
                        }
                        .buttonStyle(.plain)
                        .help("Your main metric. Click to go back to automatic.")
                        .accessibilityLabel("Main metric. Click to go back to automatic")
                    }
                }
            }
        }
    }
}
