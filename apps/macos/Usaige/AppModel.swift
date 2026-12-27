import Foundation
import SwiftUI
import UserNotifications
import WidgetKit
import os

private let log = Logger(subsystem: "app.usaige", category: "providers")

/// Everything the windows, menu bar and widget show. Main-actor only.
@MainActor
final class AppModel: ObservableObject {
    /// One account's card.
    struct ProviderState: Identifiable {
        var id: AccountID
        /// The user's name for the account; nil shows just the provider.
        var name: String?
        var connected = false
        /// Waiting for the user to finish signing in in the browser.
        var signingIn = false
        var usage: StoredProviderUsage?
        var error: String?
        var busy = false

        var provider: ProviderID { id.provider }
        /// "Claude", or "Claude Work".
        var title: String { [provider.displayName, name].compactMap { $0 }.joined(separator: " ") }
    }

    /// The user signed in to (or pasted the key of) an account that is already here.
    struct SameAccount: Error {
        /// The email, when the provider reports it.
        var email: String?
        /// The name of the account it already is.
        var existing: String
    }

    @Published private(set) var states: [ProviderState]
    @Published private(set) var lastRefresh: Date?
    @Published private(set) var isRefreshing = false
    /// The starred account (menu bar ring, small widget). Falls back to the first connected account.
    @Published private(set) var favorite: AccountID?
    /// Usage alerts at 80 / 95 % (SPEC §3.5): the global switch, sound at 95 %, and each account's own switch.
    @Published private(set) var alertsEnabled: Bool
    @Published private(set) var alertSound: Bool
    @Published private(set) var providerAlerts: [AccountID: Bool]
    /// Monthly budgets in cents (Claude API, OpenAI API, Copilot's allowance). The user's own, kept on this Mac.
    @Published private(set) var budgets: [AccountID: Double]
    /// The meter the user chose as main, per account; missing is Automatic.
    @Published private(set) var mainMeters: [AccountID: String]
    /// The latest alert per account still in its window: level and when it fired (shown on the card).
    @Published private(set) var lastAlerts: [AccountID: (level: UInt8, at: Date)] = [:]
    /// "Check for updates" (at launch and every hour, GitHub releases) and what it found.
    @Published private(set) var checkForUpdates: Bool
    @Published private(set) var availableUpdate: UpdateInfo?
    /// What "Update now" is doing with `availableUpdate`.
    @Published private(set) var updateStage = UpdateStage.page
    /// The update this start completed ("Updated to 1.3.0"), until the next "Check now".
    @Published private(set) var completedUpdate: UpdateInfo?
    @Published private(set) var isCheckingForUpdate = false
    /// The last check that worked.
    @Published private(set) var lastUpdateCheck: Date?
    /// Why the latest check failed.
    @Published private(set) var updateProblem: String?
    /// The last result is from "Check now" (it shows also while the hourly check is off).
    @Published private(set) var lastCheckWasManual = false
    /// When GitHub last answered since the app started, also with an error (unix seconds).
    private var lastUpdateAnswer: Int64?
    private var updateTask: Task<Void, Never>?
    private var downloadedUpdate: Updater.Downloaded?
    /// Asks the window to scroll to a provider's card (a click on its row in the popover).
    @Published var focusedProvider: AccountID?

    /// Demo mode (`--demo` or `USAIGE_DEMO=1`): every provider shows fixture data; nothing is fetched or stored.
    let isDemo: Bool

    private var providers: [AccountID: UsageProvider] = [:]
    private var signInTasks: [AccountID: Task<Void, Never>] = [:]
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
        if !isDemo {
            let update = Self.savedUpdate(d)
            availableUpdate = update
            updateStage = Self.firstStage(update)
            lastUpdateCheck = (d.object(forKey: "updates.lastCheck") as? Double).map { Date(timeIntervalSince1970: $0) }
        }
        #if DEBUG
        // Design reviews: `USAIGE_SNAPSHOT_UPDATE=1.0.0` shows the update button.
        if let version = ProcessInfo.processInfo.environment["USAIGE_SNAPSHOT_UPDATE"] {
            availableUpdate = UpdateInfo(version: version, url: "https://github.com/elnurastanov/usaige/releases/latest")
            updateStage = .available
        }
        #endif
        // Every provider's first account, each followed by the ones the user added.
        let added = isDemo ? [AccountID(key: "anthropic-demo"), AccountID(key: "openai_api-demo")].compactMap { $0 }
                           : (d.stringArray(forKey: "accounts") ?? []).compactMap(AccountID.init(key:))
        let ids = ProviderID.allCases.flatMap { p in [AccountID(p)] + added.filter { $0.provider == p && $0.isAdded } }
        providerAlerts = Dictionary(uniqueKeysWithValues: ids.map {
            ($0, d.object(forKey: "alerts.\($0.key)") as? Bool ?? true)
        })
        budgets = Dictionary(uniqueKeysWithValues: ids.compactMap { id in
            (d.object(forKey: "budget.\(id.key)") as? Double).map { (id, $0) }
        })
        let metrics = isDemo ? [:] : Dictionary(uniqueKeysWithValues: ids.compactMap { id in
            d.string(forKey: "metric.\(id.key)").map { (id, $0) }
        })
        mainMeters = metrics
        // The demo starts with no alerts sent, so its sample meters fire real notifications once.
        alertMarks = isDemo ? [] : (d.data(forKey: "alerts.marks")).flatMap { try? JSONDecoder().decode([StoredMark].self, from: $0) }?
            .map { AlertMark(key: $0.key, level: $0.level, windowEnd: $0.windowEnd) } ?? []
        alertTimes = isDemo ? [:] : (d.dictionary(forKey: "alerts.times") as? [String: Double])?.mapValues { Date(timeIntervalSince1970: $0) } ?? [:]

        let saved = SharedStore.load()
        let demo = isDemo
        let demoNames = ["anthropic": "Personal", "anthropic-demo": "Work", "openai_api": "Own", "openai_api-demo": "Client"]
        states = ids.map { id in
            var s = ProviderState(id: id, name: demo ? demoNames[id.key] : d.string(forKey: "name.\(id.key)"))
            if demo {
                s.connected = true
            } else {
                // Cursor and the pasted-key providers also need Usaige's key in the Keychain.
                s.connected = d.bool(forKey: "connected.\(id.key)")
                    && (id.provider != .cursor && !id.provider.usesPastedKey || SecretStore.exists(account: id.key))
                s.usage = saved.providers.first { $0.accountID == id && s.connected }
                s.usage?.name = s.name
                s.usage?.mainMeterID = metrics[id]
                s.error = s.usage?.error
            }
            return s
        }
        lastRefresh = demo || saved.updatedAt == .distantPast ? nil : saved.updatedAt
        favorite = UserDefaults.standard.string(forKey: "favoriteProvider").flatMap(AccountID.init(key:))
        for id in ids { providers[id] = makeProvider(id) }
        if !isDemo { finishUpdate(d) }
        updateLastAlerts()
        startTimer()
        Task { await refreshAll() }
        Task { await checkForUpdateIfDue() }
    }

    private func makeProvider(_ id: AccountID) -> UsageProvider {
        switch id.provider {
        case .anthropic: ClaudeProvider(id)
        case .cursor: CursorProvider(id)
        case .codex: CodexProvider(id)
        case .gemini: GeminiProvider()
        default: KeyProvider(id: id) { [weak self] in self?.budgets[id] }
        }
    }

    /// The accounts of one provider, the first one first.
    func accounts(of provider: ProviderID) -> [ProviderState] { states.filter { $0.provider == provider } }

    /// "Add account" sits on the provider's last card once one of its accounts is connected.
    func offersAnotherAccount(_ id: AccountID) -> Bool {
        let accounts = accounts(of: id.provider)
        return providerAllowsAccounts(provider: id.provider.rawValue) && accounts.last?.id == id
            && accounts.contains(where: \.connected)
    }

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

    func isFavorite(_ id: AccountID) -> Bool { favoriteState?.id == id }

    func setFavorite(_ id: AccountID) {
        favorite = id
        if !isDemo { defaults.set(id.key, forKey: "favoriteProvider") }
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

    func setProviderAlerts(_ id: AccountID, _ on: Bool) {
        providerAlerts[id] = on
        defaults.set(on, forKey: "alerts.\(id.key)")
        if on && alertsEnabled { Notifier.requestPermission() }
    }

    /// Alerts for a provider need both switches on.
    func alertsOn(_ id: AccountID) -> Bool { alertsEnabled && providerAlerts[id] != false }

    /// Sets (or clears, with nil) a monthly budget in dollars and redraws the meters.
    func setBudget(_ id: AccountID, dollars: Double?) {
        let cents = dollars.flatMap { $0 > 0 ? ($0 * 100).rounded() : nil }
        budgets[id] = cents
        if let cents { defaults.set(cents, forKey: "budget.\(id.key)") } else { defaults.removeObject(forKey: "budget.\(id.key)") }
        Task { await refresh(id); persist() }
    }

    // MARK: Actions

    /// Opens the provider's sign-in page in the user's browser and waits for them to finish there.
    func connect(_ id: AccountID) {
        guard signInTasks[id] == nil, !id.provider.usesPastedKey else { return }
        if isDemo {
            update(id) { $0.connected = true }
            Task { await refresh(id) }
            return
        }
        guard let provider = provider(id) else { return }
        update(id) { $0.signingIn = true; $0.error = nil }
        signInTasks[id] = Task { [weak self] in
            do {
                try await withTimeout(Self.signInTimeout) { try await provider.signIn() }
                guard let self else { return }
                if id.isAdded, let twin = await sameAccount(as: provider) {
                    await Task { await provider.remove() }.value
                    throw SignInError.notCompleted("That is the same account as \(twin.existing). Click Connect to try again.")
                }
                bringAppForward()
                defaults.set(true, forKey: "connected.\(id.key)")
                update(id) { $0.signingIn = false; $0.connected = true }
                await refresh(id)
                lastRefresh = .now
            } catch {
                guard let self else { return }
                let cancelled = error is CancellationError
                if !cancelled { log.error("\(id.key, privacy: .public) sign-in failed: \(userMessage(error), privacy: .private)") }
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
    func connect(_ id: AccountID, key: String, budgetDollars: Double?) async throws {
        if id.provider.hasBudget {
            let cents = budgetDollars.flatMap { $0 > 0 ? ($0 * 100).rounded() : nil }
            budgets[id] = cents
            if let cents { defaults.set(cents, forKey: "budget.\(id.key)") }
        }
        if isDemo {
            update(id) { $0.connected = true }
            await refresh(id)
            return
        }
        guard let provider = providers[id] as? KeyProvider else { return }
        let snapshot = try await provider.connect(key: key)
        defaults.set(true, forKey: "connected.\(id.key)")
        update(id) { s in
            s.connected = true
            s.error = nil
            s.usage = stored(snapshot, for: id)
        }
        lastRefresh = .now
        persist()
    }

    // MARK: Several accounts

    /// Why `name` can't be used for an account of `provider` (another one has it), or nil.
    func nameProblem(_ name: String, for provider: ProviderID, except id: AccountID? = nil) -> String? {
        accountNameProblem(name: name, others: accounts(of: provider).filter { $0.id != id }.compactMap(\.name),
                           providerName: provider.displayName)
    }

    /// Adds another account: signs in to it (browser) or, for pasted-key providers, checks its key. Nothing is kept
    /// when that fails, is cancelled, or turns out to be an account that is already here (`SameAccount`).
    func addAccount(_ provider: ProviderID, name: String, key: String? = nil, budgetDollars: Double? = nil) async throws {
        let id = AccountID(key: newAccountKey(provider: provider.rawValue, random: .random(in: 1 ... .max)))!
        let budget = budgetDollars.flatMap { provider.hasBudget && $0 > 0 ? ($0 * 100).rounded() : nil }
        budgets[id] = budget
        if !isDemo {
            let new = makeProvider(id)
            do {
                if let key {
                    _ = try await (new as? KeyProvider)?.connect(key: key)
                } else {
                    try await withTimeout(Self.signInTimeout) { try await new.signIn() }
                    bringAppForward()
                }
                if let twin = await sameAccount(as: new) { throw twin }
                try Task.checkCancellation()
            } catch {
                budgets[id] = nil
                // In a task of its own: this one may be cancelled, which would stop the CLI's sign-out too.
                await Task { await new.remove() }.value
                throw error
            }
            defaults.set((defaults.stringArray(forKey: "accounts") ?? []) + [id.key], forKey: "accounts")
            defaults.set(true, forKey: "connected.\(id.key)")
            if let budget { defaults.set(budget, forKey: "budget.\(id.key)") }
        }
        providers[id] = makeProvider(id)
        let last = states.lastIndex { $0.provider == provider } ?? states.endIndex - 1
        states.insert(ProviderState(id: id, connected: true), at: last + 1)
        setName(id, name)
        focusedProvider = id
        await refresh(id)
        lastRefresh = .now
        persist()
    }

    /// Whether `provider` is signed in to an account another card of the same provider already shows.
    private func sameAccount(as provider: UsageProvider) async -> SameAccount? {
        guard let identity = await provider.identity() else { return nil }
        for other in accounts(of: provider.id.provider) where other.connected && other.id != provider.id {
            if await self.provider(other.id)?.identity() == identity {
                return SameAccount(email: other.usage?.account, existing: other.name ?? other.provider.displayName)
            }
        }
        return nil
    }

    /// Names an account. An empty name takes a provider's first account back to just "Claude".
    func setName(_ id: AccountID, _ name: String) {
        let clean = cleanAccountName(name: name)
        guard !clean.isEmpty || !id.isAdded, nameProblem(clean, for: id.provider, except: id) == nil else { return }
        update(id) { $0.name = clean.isEmpty ? nil : clean; $0.usage?.name = $0.name }
        if !isDemo { defaults.set(clean.isEmpty ? nil : clean, forKey: "name.\(id.key)") }
        persist()
    }

    /// Takes an added account out of Usaige: its key or sign-in folder, its settings and its card.
    func removeAccount(_ id: AccountID) {
        guard id.isAdded else { return }
        cancelSignIn(id)
        states.removeAll { $0.id == id }
        budgets[id] = nil
        providerAlerts[id] = nil
        mainMeters[id] = nil
        if favorite == id { favorite = nil }
        alertMarks.removeAll { $0.key.hasPrefix("\(id.key)/") }
        alertTimes = alertTimes.filter { !$0.key.hasPrefix("\(id.key)/") }
        updateLastAlerts()
        guard !isDemo else { return }
        defaults.set((defaults.stringArray(forKey: "accounts") ?? []).filter { $0 != id.key }, forKey: "accounts")
        for setting in ["connected", "name", "alerts", "budget", "metric", "collapsed"] {
            defaults.removeObject(forKey: "\(setting).\(id.key)")
        }
        if defaults.string(forKey: "favoriteProvider") == id.key { defaults.removeObject(forKey: "favoriteProvider") }
        saveAlertMarks()
        persist()
        if let provider = providers.removeValue(forKey: id) { Task { await provider.remove() } }
    }

    /// Chooses the main metric (menu bar, ring, popover row, small widget); nil goes back to Automatic.
    func setMainMeter(_ id: AccountID, _ meter: String?) {
        mainMeters[id] = meter
        update(id) { $0.usage?.mainMeterID = meter }
        if !isDemo { defaults.set(meter, forKey: "metric.\(id.key)") }
        persist()
    }

    func setCheckForUpdates(_ on: Bool) {
        checkForUpdates = on
        defaults.set(on, forKey: "updates.check")
        updateProblem = nil
        lastCheckWasManual = false
        if on {
            lastUpdateAnswer = nil // look right away
            Task { await checkForUpdateIfDue() }
        } else {
            cancelUpdate()
            availableUpdate = nil
            defaults.removeObject(forKey: "updates.found")
        }
    }

    /// The hourly check, when it is on and an hour has passed since GitHub last answered.
    private func checkForUpdateIfDue() async {
        #if DEBUG
        guard ProcessInfo.processInfo.environment["USAIGE_SNAPSHOT_UPDATE"] == nil else { return }
        #endif
        guard checkForUpdates, updateCheckDue(now: Int64(Date().timeIntervalSince1970), lastAnswer: lastUpdateAnswer) else { return }
        await checkForUpdate(manual: false)
    }

    /// Asks GitHub for the latest release. `manual`: "Check now", which works also while the hourly check is off.
    func checkForUpdate(manual: Bool) async {
        guard !isDemo, !isCheckingForUpdate, !updateStage.isBusy else { return }
        isCheckingForUpdate = true
        if manual { completedUpdate = nil }
        defer { isCheckingForUpdate = false }
        let r = await HTTP.send(updateCheckRequest())
        if r.status != 0 { lastUpdateAnswer = Int64(Date().timeIntervalSince1970) }
        // Switched off while the hourly check was asking: its answer isn't wanted any more.
        guard manual || checkForUpdates else { return }
        let update: UpdateInfo?
        do {
            update = try updateParseLatest(status: r.status, body: r.body, currentVersion: Self.version)
        } catch {
            updateProblem = updateCheckProblem(status: r.status)
            return
        }
        updateProblem = nil
        lastCheckWasManual = manual
        lastUpdateCheck = .now
        defaults.set(Date().timeIntervalSince1970, forKey: "updates.lastCheck")
        // Another version than the one that is downloaded or failed starts afresh, and so does one that had no signed file.
        if update?.version != availableUpdate?.version || updateStage == .page {
            updateStage = Self.firstStage(update)
            downloadedUpdate = nil
        }
        availableUpdate = update
        Self.save(update, "updates.found")
    }

    // MARK: Updating

    /// "Update now" and "Try again": downloads the update and checks it. Installing takes another click.
    func downloadUpdate() {
        guard let update = availableUpdate, !updateStage.isBusy, updateStage != .ready,
              let from = Self.download(update) else { return }
        updateStage = .downloading(done: 0, total: 0)
        updateTask = Task { [weak self] in
            do {
                let file = try await Updater.fetch(from) { [weak self] done, total in
                    Task { @MainActor in self?.updateProgress(done, total) }
                }
                guard !Task.isCancelled else { return }
                self?.downloadedUpdate = file
                self?.updateStage = .ready
            } catch {
                guard !Task.isCancelled else { return }
                log.warning("update download failed: \(String(describing: error))")
                let problem = error as? Updater.Problem ?? .stopped
                self?.updateStage = problem == .missing ? .page : .failed(problem)
            }
        }
    }

    /// Whole percents only: every change redraws the window and the menu bar item.
    private func updateProgress(_ done: Int64, _ total: Int64) {
        guard case let .downloading(oldDone, oldTotal) = updateStage,
              oldTotal != total || UpdateCopy.percent(oldDone, total) != UpdateCopy.percent(done, total) else { return }
        updateStage = .downloading(done: done, total: total)
    }

    /// Stops a download that is running. What there is of it is deleted.
    func cancelUpdate() {
        guard case .downloading = updateStage else { return }
        updateTask?.cancel()
        updateTask = nil
        updateStage = .available
    }

    /// "Restart to update": replaces the app, quits and opens the new version. Only ever from a click.
    func installUpdate() {
        guard updateStage == .ready, let file = downloadedUpdate else { return }
        updateStage = .installing
        Self.save(availableUpdate, "updates.installing")
        Task {
            do {
                try await Updater.install(file)
                Updater.restart()
            } catch {
                log.warning("update not installed: \(String(describing: error))")
                defaults.removeObject(forKey: "updates.installing")
                downloadedUpdate = nil
                updateStage = .failed(error as? Updater.Problem ?? .notInstalled)
            }
        }
    }

    /// What the update button does now.
    func runUpdate() {
        guard let update = availableUpdate else { return }
        switch updateCopy?.action {
        case .openPage: openReleasePage(update)
        case .download: downloadUpdate()
        case .install: installUpdate()
        case nil: break
        }
    }

    func openReleasePage(_ update: UpdateInfo) {
        if let url = URL(string: update.url) { NSWorkspace.shared.open(url) }
    }

    /// nil when there is no newer version.
    var updateCopy: UpdateCopy? {
        availableUpdate.map { UpdateCopy(version: $0.version, current: Self.version, stage: updateStage) }
    }

    private static func download(_ update: UpdateInfo) -> UpdateDownload? {
        Updater.canInstall ? updateDownload(version: update.version, package: .macDmg) : nil
    }

    private static func firstStage(_ update: UpdateInfo?) -> UpdateStage {
        guard let update, download(update) != nil else { return .page }
        return .available
    }

    /// After a start: whether the update that was being installed when Usaige last quit is this version.
    private func finishUpdate(_ d: UserDefaults) {
        let note = Self.savedNote(d, "updates.installing")
        d.removeObject(forKey: "updates.installing")
        Updater.cleanUp()
        guard let note else { return }
        if note.update.version == Self.version {
            completedUpdate = note.update
        } else if note.from == Self.version, note.update.version == availableUpdate?.version, updateStage == .available {
            updateStage = .failed(.notInstalled)
        }
    }

    /// Keeps a release together with the version that is running now.
    private static func save(_ update: UpdateInfo?, _ key: String) {
        if let update, let data = try? JSONEncoder().encode(["version": update.version, "url": update.url, "from": version]) {
            UserDefaults.standard.set(data, forKey: key)
        } else {
            UserDefaults.standard.removeObject(forKey: key)
        }
    }

    /// What an earlier check found, until the app itself is updated.
    private static func savedUpdate(_ d: UserDefaults) -> UpdateInfo? {
        savedNote(d, "updates.found").flatMap { $0.from == version ? $0.update : nil }
    }

    private static func savedNote(_ d: UserDefaults, _ key: String) -> (update: UpdateInfo, from: String)? {
        guard let data = d.data(forKey: key),
              let note = try? JSONDecoder().decode([String: String].self, from: data),
              let version = note["version"], let url = note["url"], let from = note["from"] else { return nil }
        return (UpdateInfo(version: version, url: url), from)
    }

    private static let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "0.0.0"

    func cancelSignIn(_ id: AccountID) {
        signInTasks[id]?.cancel()
    }

    /// Signs out: deletes Usaige's tokens for the provider. The provider account is untouched.
    func disconnect(_ id: AccountID) {
        cancelSignIn(id)
        if !isDemo {
            provider(id)?.signOut()
            defaults.set(false, forKey: "connected.\(id.key)")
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

    /// nil once an added account has been removed.
    private func provider(_ id: AccountID) -> UsageProvider? { providers[id] }

    private func refresh(_ id: AccountID) async {
        guard let provider = provider(id) else { return }
        update(id) { $0.busy = true }
        do {
            let snapshot = try await isDemo ? demoSnapshot(id) : provider.fetch()
            // Disconnected or removed while the answer was on its way.
            guard states.contains(where: { $0.id == id && $0.connected }) else { return update(id) { $0.busy = false } }
            update(id) { s in
                s.busy = false
                s.error = nil
                s.usage = stored(snapshot, for: id)
            }
            runAlertCheck(id, snapshot)
        } catch {
            guard states.contains(where: { $0.id == id && $0.connected }) else { return update(id) { $0.busy = false } }
            let message = userMessage(error)
            log.error("\(id.key, privacy: .public) refresh failed: \(message, privacy: .private)")
            if (error as? CoreError)?.needsSignIn == true {
                // The provider ended the sign-in: back to "Connect".
                provider.signOut()
                defaults.set(false, forKey: "connected.\(id.key)")
                update(id) { $0.busy = false; $0.connected = false; $0.usage = nil; $0.error = message }
            } else {
                update(id) { $0.busy = false; $0.error = message; $0.usage?.error = message }
            }
        }
    }

    private func demoSnapshot(_ id: AccountID) throws -> UsageSnapshot {
        let demo = id.isAdded ? demoSecondAccount(provider: id.provider.rawValue)
                              : demoSnapshots().first { $0.provider == id.provider.rawValue }
        guard var s = demo else {
            throw CoreError.Parse(message: "No demo data.")
        }
        // A budget set in the demo applies like a real one.
        if id.provider.hasBudget, let i = s.meters.firstIndex(where: { $0.unit == .cents }), let used = s.meters[i].used {
            let budget = budgets[id] ?? s.meters[i].limit
            s.meters[i].limit = budget
            s.meters[i].usedPercent = budget.map { used / $0 * 100 }
        }
        return s
    }

    /// Runs the core's alert check after every refresh (also while alerts are off, so turning them on later
    /// doesn't fire for an old crossing) and shows what it returns when the provider's alerts are on.
    private func runAlertCheck(_ id: AccountID, _ snapshot: UsageSnapshot) {
        let result = checkAlerts(
            account: id.key, name: states.first { $0.id == id }?.title ?? id.provider.displayName, snapshot: snapshot, marks: alertMarks,
            soundAt95: alertSound, now: Int64(Date().timeIntervalSince1970)
        )
        alertMarks = result.marks
        for alert in result.alerts {
            alertTimes["\(alert.account)/\(alert.meterId)"] = .now
            if alertsOn(id) { Notifier.show(alert) }
        }
        if !isDemo { saveAlertMarks() }
        updateLastAlerts()
    }

    private func saveAlertMarks() {
        let stored = alertMarks.map { StoredMark(key: $0.key, level: $0.level, windowEnd: $0.windowEnd) }
        defaults.set(try? JSONEncoder().encode(stored), forKey: "alerts.marks")
        defaults.set(alertTimes.mapValues { $0.timeIntervalSince1970 }, forKey: "alerts.times")
    }

    private func updateLastAlerts() {
        var latest: [AccountID: (level: UInt8, at: Date)] = [:]
        for mark in alertMarks where mark.level > 0 {
            guard let id = AccountID(key: String(mark.key.split(separator: "/").first ?? "")),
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

    private func update(_ id: AccountID, _ change: (inout ProviderState) -> Void) {
        guard let i = states.firstIndex(where: { $0.id == id }) else { return }
        change(&states[i])
    }

    /// Writes what the widget needs and asks WidgetKit to redraw.
    private func persist() {
        // The demo never overwrites the real usage file (the widget keeps showing real data).
        guard !isDemo else { return }
        let providers = connectedProviders.map { s -> StoredProviderUsage in
            // Connected but never fetched: still list it so the widget can say it needs attention.
            var u = s.usage ?? StoredProviderUsage(provider: s.provider, plan: nil, account: nil, meters: [], fetchedAt: nil, error: nil,
                                                       accountKey: s.id.isAdded ? s.id.key : nil, name: s.name)
            u.error = s.error
            return u
        }
        try? SharedStore.save(UsagePayload(updatedAt: lastRefresh ?? .now, providers: providers,
                                           favorite: favoriteState?.provider, favoriteAccount: favoriteState?.id))
        WidgetCenter.shared.reloadAllTimelines()
    }

    private func startTimer() {
        timer?.invalidate()
        timer = Timer.scheduledTimer(withTimeInterval: Self.refreshInterval, repeats: true) { [weak self] _ in
            Task { @MainActor in await self?.refreshAll() }
            // Looks whether an hour has passed: that also catches up soon after sleep or being offline.
            Task { @MainActor in await self?.checkForUpdateIfDue() }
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

    private func stored(_ s: UsageSnapshot, for id: AccountID) -> StoredProviderUsage {
        StoredProviderUsage(
            provider: id.provider,
            plan: s.plan,
            account: s.account,
            meters: s.meters.map { m in
                StoredMeter(
                    id: m.id, label: m.label, usedPercent: m.usedPercent, used: m.used, limit: m.limit,
                    unit: Self.storedUnit(m.unit),
                    resetsAt: m.resetsAt.map { Date(timeIntervalSince1970: TimeInterval($0)) },
                    windowSeconds: m.windowSeconds.map { TimeInterval($0) }
                )
            },
            fetchedAt: Date(timeIntervalSince1970: TimeInterval(s.fetchedAt)),
            error: nil,
            accountKey: id.isAdded ? id.key : nil,
            name: states.first { $0.id == id }?.name,
            mainMeterID: mainMeters[id]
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
        content.threadIdentifier = alert.account
        let request = UNNotificationRequest(
            identifier: "\(alert.account)/\(alert.meterId)/\(alert.level)", content: content, trigger: nil
        )
        UNUserNotificationCenter.current().add(request)
    }
}
