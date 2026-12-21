import Foundation
import SwiftUI
import UserNotifications
import WidgetKit
import os

private let log = Logger(subsystem: "app.usaige", category: "providers")

/// Everything the windows, menu bar and widget show. Main-actor only.
@MainActor
final class AppModel: ObservableObject {
    struct ProviderState: Identifiable {
        var id: ProviderID
        var connected = false
        /// Waiting for the user to finish signing in in the browser.
        var signingIn = false
        var usage: StoredProviderUsage?
        var error: String?
        var busy = false
    }

    @Published private(set) var states: [ProviderState]
    @Published private(set) var lastRefresh: Date?
    @Published private(set) var isRefreshing = false
    /// The starred provider (menu bar ring, small widget). Falls back to the first connected provider.
    @Published private(set) var favorite: ProviderID?
    /// Usage alerts at 80 / 95 % (SPEC §3.5): the global switch, sound at 95 %, and each provider's own switch.
    @Published private(set) var alertsEnabled: Bool
    @Published private(set) var alertSound: Bool
    @Published private(set) var providerAlerts: [ProviderID: Bool]
    /// Monthly budgets in cents (Claude API, OpenAI API, Copilot's allowance). The user's own, kept on this Mac.
    @Published private(set) var budgets: [ProviderID: Double]
    /// The latest alert per provider still in its window: level and when it fired (shown on the card).
    @Published private(set) var lastAlerts: [ProviderID: (level: UInt8, at: Date)] = [:]
    /// "Check for updates" (once a day, GitHub releases) and what it found.
    @Published private(set) var checkForUpdates: Bool
    @Published private(set) var availableUpdate: UpdateInfo?
    /// Asks the window to scroll to a provider's card (a click on its row in the popover).
    @Published var focusedProvider: ProviderID?

    /// Demo mode (`--demo` or `USAIGE_DEMO=1`): every provider shows fixture data; nothing is fetched or stored.
    let isDemo: Bool

    private var providers: [ProviderID: UsageProvider] = [:]
    private var signInTasks: [ProviderID: Task<Void, Never>] = [:]
    private let defaults = UserDefaults.standard
    private var timer: Timer?
    private var alertMarks: [AlertMark]
    private var alertTimes: [String: Date]

    /// Refresh every 5 minutes; limits move slowly and providers rate-limit.
    static let refreshInterval: TimeInterval = 5 * 60
    /// How long to wait for the user in the browser.
    static let signInTimeout: Double = 5 * 60

    init() {
        // Demo mode exists in debug builds only (SPEC §10).
        #if DEBUG
        isDemo = CommandLine.arguments.contains("--demo") || ProcessInfo.processInfo.environment["USAIGE_DEMO"] == "1"
        #else
        isDemo = false
        #endif
        let d = UserDefaults.standard
        alertsEnabled = d.object(forKey: "alerts.enabled") as? Bool ?? true
        alertSound = d.object(forKey: "alerts.sound95") as? Bool ?? true
        checkForUpdates = d.object(forKey: "updates.check") as? Bool ?? true
        #if DEBUG
        // Design reviews: `USAIGE_SNAPSHOT_UPDATE=1.0.0` shows the update button.
        if let version = ProcessInfo.processInfo.environment["USAIGE_SNAPSHOT_UPDATE"] {
            availableUpdate = UpdateInfo(version: version, url: "https://github.com/elnurastanov/usaige/releases/latest")
        }
        #endif
        providerAlerts = Dictionary(uniqueKeysWithValues: ProviderID.allCases.map {
            ($0, d.object(forKey: "alerts.\($0.rawValue)") as? Bool ?? true)
        })
        budgets = Dictionary(uniqueKeysWithValues: ProviderID.allCases.compactMap { id in
            (d.object(forKey: "budget.\(id.rawValue)") as? Double).map { (id, $0) }
        })
        // The demo starts with no alerts sent, so its sample meters fire real notifications once.
        alertMarks = isDemo ? [] : (d.data(forKey: "alerts.marks")).flatMap { try? JSONDecoder().decode([StoredMark].self, from: $0) }?
            .map { AlertMark(key: $0.key, level: $0.level, windowEnd: $0.windowEnd) } ?? []
        alertTimes = isDemo ? [:] : (d.dictionary(forKey: "alerts.times") as? [String: Double])?.mapValues { Date(timeIntervalSince1970: $0) } ?? [:]

        let saved = SharedStore.load()
        let demo = isDemo
        states = ProviderID.allCases.map { id in
            var s = ProviderState(id: id)
            if demo {
                s.connected = true
            } else {
                // Cursor and the pasted-key providers also need Usaige's key in the Keychain.
                s.connected = UserDefaults.standard.bool(forKey: "connected.\(id.rawValue)")
                    && (id != .cursor || CursorProvider.hasKey)
                    && (!id.usesPastedKey || SecretStore.exists(account: id.rawValue))
                s.usage = saved.providers.first { $0.provider == id && s.connected }
                s.error = s.usage?.error
            }
            return s
        }
        lastRefresh = demo || saved.updatedAt == .distantPast ? nil : saved.updatedAt
        favorite = UserDefaults.standard.string(forKey: "favoriteProvider").flatMap(ProviderID.init(rawValue:))
        providers = [.anthropic: ClaudeProvider(), .cursor: CursorProvider(), .codex: CodexProvider(),
                     .gemini: GeminiProvider()]
        for id in ProviderID.allCases where id.usesPastedKey {
            providers[id] = KeyProvider(id: id) { [weak self] in self?.budgets[id] }
        }
        updateLastAlerts()
        startTimer()
        Task { await refreshAll() }
    }

    func state(_ id: ProviderID) -> ProviderState { states.first { $0.id == id }! }

    var connectedProviders: [ProviderState] { states.filter(\.connected) }

    /// The provider shown in the menu bar ring and the small widget.
    var favoriteState: ProviderState? {
        connectedProviders.first { $0.id == favorite } ?? connectedProviders.first
    }

    /// Connected providers with the favorite first (menu bar dropdown).
    var connectedFavoriteFirst: [ProviderState] {
        let fav = favoriteState?.id
        return connectedProviders.filter { $0.id == fav } + connectedProviders.filter { $0.id != fav }
    }

    func isFavorite(_ id: ProviderID) -> Bool { favoriteState?.id == id }

    func setFavorite(_ id: ProviderID) {
        favorite = id
        if !isDemo { defaults.set(id.rawValue, forKey: "favoriteProvider") }
        persist()
    }

    // MARK: Alerts and budgets

    func setAlertsEnabled(_ on: Bool) {
        alertsEnabled = on
        defaults.set(on, forKey: "alerts.enabled")
        if on { Notifier.requestPermission() }
    }

    func setAlertSound(_ on: Bool) {
        alertSound = on
        defaults.set(on, forKey: "alerts.sound95")
    }

    func setProviderAlerts(_ id: ProviderID, _ on: Bool) {
        providerAlerts[id] = on
        defaults.set(on, forKey: "alerts.\(id.rawValue)")
        if on && alertsEnabled { Notifier.requestPermission() }
    }

    /// Alerts for a provider need both switches on.
    func alertsOn(_ id: ProviderID) -> Bool { alertsEnabled && providerAlerts[id] != false }

    /// Sets (or clears, with nil) a monthly budget in dollars and redraws the meters.
    func setBudget(_ id: ProviderID, dollars: Double?) {
        let cents = dollars.flatMap { $0 > 0 ? ($0 * 100).rounded() : nil }
        budgets[id] = cents
        if let cents { defaults.set(cents, forKey: "budget.\(id.rawValue)") } else { defaults.removeObject(forKey: "budget.\(id.rawValue)") }
        Task { await refresh(id); persist() }
    }

    // MARK: Actions

    /// Opens the provider's sign-in page in the user's browser and waits for them to finish there.
    func connect(_ id: ProviderID) {
        guard signInTasks[id] == nil, !id.usesPastedKey else { return }
        if isDemo {
            update(id) { $0.connected = true }
            Task { await refresh(id) }
            return
        }
        update(id) { $0.signingIn = true; $0.error = nil }
        let provider = provider(id)
        signInTasks[id] = Task { [weak self] in
            do {
                try await withTimeout(Self.signInTimeout) { try await provider.signIn() }
                guard let self else { return }
                bringAppForward()
                defaults.set(true, forKey: "connected.\(id.rawValue)")
                update(id) { $0.signingIn = false; $0.connected = true }
                await refresh(id)
                lastRefresh = .now
            } catch {
                guard let self else { return }
                let cancelled = error is CancellationError
                if !cancelled { log.error("\(id.rawValue, privacy: .public) sign-in failed: \(userMessage(error), privacy: .private)") }
                update(id) { s in
                    s.signingIn = false
                    s.error = cancelled ? nil : userMessage(error)
                }
            }
            self?.signInTasks[id] = nil
            self?.persist()
        }
    }

    /// Connects a pasted-key provider: reads usage with the key first and keeps it only when that works.
    /// Throws with a message for the sheet.
    func connect(_ id: ProviderID, key: String, budgetDollars: Double?) async throws {
        if id.hasBudget {
            let cents = budgetDollars.flatMap { $0 > 0 ? ($0 * 100).rounded() : nil }
            budgets[id] = cents
            if let cents { defaults.set(cents, forKey: "budget.\(id.rawValue)") }
        }
        if isDemo {
            update(id) { $0.connected = true }
            await refresh(id)
            return
        }
        guard let provider = providers[id] as? KeyProvider else { return }
        let snapshot = try await provider.connect(key: key)
        defaults.set(true, forKey: "connected.\(id.rawValue)")
        update(id) { s in
            s.connected = true
            s.error = nil
            s.usage = Self.stored(snapshot)
        }
        lastRefresh = .now
        persist()
        await checkForUpdateIfDue()
    }

    func setCheckForUpdates(_ on: Bool) {
        checkForUpdates = on
        defaults.set(on, forKey: "updates.check")
        if on {
            Task { await checkForUpdateIfDue() }
        } else {
            availableUpdate = nil
        }
    }

    /// Asks GitHub for the latest release at most once a day (core `update_check_request`). Quiet on failure:
    /// the next day tries again.
    private func checkForUpdateIfDue() async {
        guard checkForUpdates, !isDemo else { return }
        let last = defaults.double(forKey: "updates.lastCheck")
        let current = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "0.0.0"
        if Date().timeIntervalSince1970 - last < 24 * 3600 {
            // Keep showing what the last check found until the app itself is updated.
            if availableUpdate == nil, let data = defaults.data(forKey: "updates.found"),
               let found = try? JSONDecoder().decode([String: String].self, from: data),
               let version = found["version"], let url = found["url"], found["from"] == current {
                availableUpdate = UpdateInfo(version: version, url: url)
            }
            return
        }
        let r = await HTTP.send(updateCheckRequest())
        guard r.status != 0 else { return }
        let update: UpdateInfo?
        do { update = try updateParseLatest(status: r.status, body: r.body, currentVersion: current) } catch { return }
        defaults.set(Date().timeIntervalSince1970, forKey: "updates.lastCheck")
        availableUpdate = update
        if let update, let data = try? JSONEncoder().encode(["version": update.version, "url": update.url, "from": current]) {
            defaults.set(data, forKey: "updates.found")
        } else {
            defaults.removeObject(forKey: "updates.found")
        }
    }

    func cancelSignIn(_ id: ProviderID) {
        signInTasks[id]?.cancel()
    }

    /// Signs out: deletes Usaige's tokens for the provider. The provider account is untouched.
    func disconnect(_ id: ProviderID) {
        cancelSignIn(id)
        if !isDemo {
            provider(id).signOut()
            defaults.set(false, forKey: "connected.\(id.rawValue)")
        }
        update(id) { $0.connected = false; $0.usage = nil; $0.error = nil }
        persist()
    }

    func refreshAll() async {
        guard !isRefreshing else { return }
        isRefreshing = true
        defer { isRefreshing = false }
        await withTaskGroup(of: Void.self) { group in
            for s in states where s.connected {
                group.addTask { await self.refresh(s.id) }
            }
        }
        lastRefresh = .now
        persist()
    }

    // MARK: Internals

    private func provider(_ id: ProviderID) -> UsageProvider { providers[id]! }

    private func refresh(_ id: ProviderID) async {
        update(id) { $0.busy = true }
        do {
            let snapshot = try await isDemo ? demoSnapshot(id) : provider(id).fetch()
            update(id) { s in
                s.busy = false
                s.error = nil
                s.usage = Self.stored(snapshot)
            }
            runAlertCheck(id, snapshot)
        } catch {
            let message = userMessage(error)
            log.error("\(id.rawValue, privacy: .public) refresh failed: \(message, privacy: .private)")
            if (error as? CoreError)?.needsSignIn == true {
                // The provider ended the sign-in: back to "Connect".
                provider(id).signOut()
                defaults.set(false, forKey: "connected.\(id.rawValue)")
                update(id) { $0.busy = false; $0.connected = false; $0.usage = nil; $0.error = message }
            } else {
                update(id) { $0.busy = false; $0.error = message; $0.usage?.error = message }
            }
        }
    }

    private func demoSnapshot(_ id: ProviderID) throws -> UsageSnapshot {
        guard var s = demoSnapshots().first(where: { $0.provider == id.rawValue }) else {
            throw CoreError.Parse(message: "No demo data.")
        }
        // A budget set in the demo applies like a real one.
        if id.hasBudget, let i = s.meters.firstIndex(where: { $0.unit == .cents }), let used = s.meters[i].used {
            let budget = budgets[id] ?? s.meters[i].limit
            s.meters[i].limit = budget
            s.meters[i].usedPercent = budget.map { used / $0 * 100 }
        }
        return s
    }

    /// Runs the core's alert check after every refresh (also while alerts are off, so turning them on later
    /// doesn't fire for an old crossing) and shows what it returns when the provider's alerts are on.
    private func runAlertCheck(_ id: ProviderID, _ snapshot: UsageSnapshot) {
        let result = checkAlerts(
            providerName: id.displayName, snapshot: snapshot, marks: alertMarks,
            soundAt95: alertSound, now: Int64(Date().timeIntervalSince1970)
        )
        alertMarks = result.marks
        for alert in result.alerts {
            alertTimes["\(alert.provider)/\(alert.meterId)"] = .now
            if alertsOn(id) { Notifier.show(alert) }
        }
        if !isDemo {
            let stored = alertMarks.map { StoredMark(key: $0.key, level: $0.level, windowEnd: $0.windowEnd) }
            defaults.set(try? JSONEncoder().encode(stored), forKey: "alerts.marks")
            defaults.set(alertTimes.mapValues { $0.timeIntervalSince1970 }, forKey: "alerts.times")
        }
        updateLastAlerts()
    }

    private func updateLastAlerts() {
        var latest: [ProviderID: (level: UInt8, at: Date)] = [:]
        for mark in alertMarks where mark.level > 0 {
            guard let id = ProviderID(rawValue: String(mark.key.split(separator: "/").first ?? "")),
                  let at = alertTimes[mark.key] else { continue }
            if let current = latest[id], current.level >= mark.level { continue }
            latest[id] = (mark.level, at)
        }
        lastAlerts = latest
    }

    private struct StoredMark: Codable {
        var key: String
        var level: UInt8
        var windowEnd: Int64?
    }

    private func update(_ id: ProviderID, _ change: (inout ProviderState) -> Void) {
        guard let i = states.firstIndex(where: { $0.id == id }) else { return }
        change(&states[i])
    }

    /// Writes what the widget needs and asks WidgetKit to redraw.
    private func persist() {
        // The demo never overwrites the real usage file (the widget keeps showing real data).
        guard !isDemo else { return }
        let providers = connectedProviders.map { s -> StoredProviderUsage in
            // Connected but never fetched: still list it so the widget can say it needs attention.
            var u = s.usage ?? StoredProviderUsage(provider: s.id, plan: nil, account: nil, meters: [], fetchedAt: nil, error: nil)
            u.error = s.error
            return u
        }
        try? SharedStore.save(UsagePayload(updatedAt: lastRefresh ?? .now, providers: providers, favorite: favoriteState?.id))
        WidgetCenter.shared.reloadAllTimelines()
    }

    private func startTimer() {
        timer?.invalidate()
        timer = Timer.scheduledTimer(withTimeInterval: Self.refreshInterval, repeats: true) { [weak self] _ in
            Task { @MainActor in await self?.refreshAll() }
        }
        timer?.tolerance = 30
    }

    private static func storedUnit(_ unit: MeterUnit) -> StoredUnit {
        switch unit {
        case .percent: .percent
        case .cents: .cents
        case .requests: .requests
        case .balance: .balance
        }
    }

    static func stored(_ s: UsageSnapshot) -> StoredProviderUsage {
        StoredProviderUsage(
            provider: ProviderID(rawValue: s.provider) ?? .anthropic,
            plan: s.plan,
            account: s.account,
            meters: s.meters.map { m in
                StoredMeter(
                    id: m.id, label: m.label, usedPercent: m.usedPercent, used: m.used, limit: m.limit,
                    unit: storedUnit(m.unit),
                    resetsAt: m.resetsAt.map { Date(timeIntervalSince1970: TimeInterval($0)) },
                    windowSeconds: m.windowSeconds.map { TimeInterval($0) }
                )
            },
            fetchedAt: Date(timeIntervalSince1970: TimeInterval(s.fetchedAt)),
            error: nil
        )
    }
}

/// System notifications for usage alerts. 80 % is silent, 95 % plays the default sound when allowed.
/// A click on one opens the menu bar popover (see `AppDelegate`).
enum Notifier {
    static func requestPermission() {
        UNUserNotificationCenter.current().requestAuthorization(options: [.alert, .sound]) { _, _ in }
    }

    static func show(_ alert: UsageAlert) {
        let content = UNMutableNotificationContent()
        content.title = alert.title
        content.body = alert.body
        content.sound = alert.sound ? .default : nil
        content.interruptionLevel = .active
        content.threadIdentifier = alert.provider
        let request = UNNotificationRequest(
            identifier: "\(alert.provider)/\(alert.meterId)/\(alert.level)", content: content, trigger: nil
        )
        UNUserNotificationCenter.current().add(request)
    }
}
