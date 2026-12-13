import Foundation
import SwiftUI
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

    private let providers: [ProviderID: UsageProvider] = [
        .anthropic: ClaudeProvider(),
        .cursor: CursorProvider(),
    ]
    private var signInTasks: [ProviderID: Task<Void, Never>] = [:]
    private let defaults = UserDefaults.standard
    private var timer: Timer?

    /// Refresh every 5 minutes; limits move slowly and providers rate-limit.
    static let refreshInterval: TimeInterval = 5 * 60
    /// How long to wait for the user in the browser.
    static let signInTimeout: Double = 5 * 60

    init() {
        let saved = SharedStore.load()
        states = ProviderID.allCases.map { id in
            var s = ProviderState(id: id)
            // Cursor also needs Usaige's key in the Keychain; Claude Code keeps its own sign-in.
            s.connected = UserDefaults.standard.bool(forKey: "connected.\(id.rawValue)")
                && (id != .cursor || CursorProvider.hasKey)
            s.usage = saved.providers.first { $0.provider == id && s.connected }
            s.error = s.usage?.error
            return s
        }
        lastRefresh = saved.updatedAt == .distantPast ? nil : saved.updatedAt
        favorite = UserDefaults.standard.string(forKey: "favoriteProvider").flatMap(ProviderID.init(rawValue:))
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
        defaults.set(id.rawValue, forKey: "favoriteProvider")
        persist()
    }

    // MARK: Actions

    /// Opens the provider's sign-in page in the user's browser and waits for them to finish there.
    func connect(_ id: ProviderID) {
        guard signInTasks[id] == nil else { return }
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

    func cancelSignIn(_ id: ProviderID) {
        signInTasks[id]?.cancel()
    }

    /// Signs out: deletes Usaige's tokens for the provider. The provider account is untouched.
    func disconnect(_ id: ProviderID) {
        cancelSignIn(id)
        provider(id).signOut()
        defaults.set(false, forKey: "connected.\(id.rawValue)")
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
            let snapshot = try await provider(id).fetch()
            update(id) { s in
                s.busy = false
                s.error = nil
                s.usage = Self.stored(snapshot)
            }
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

    private func update(_ id: ProviderID, _ change: (inout ProviderState) -> Void) {
        guard let i = states.firstIndex(where: { $0.id == id }) else { return }
        change(&states[i])
    }

    /// Writes what the widget needs and asks WidgetKit to redraw.
    private func persist() {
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
