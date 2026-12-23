import AppKit
import CryptoKit
import Foundation
import SystemConfiguration

/// One account of a provider Usaige can show usage for.
///
/// Rules (SPEC §5): Usaige never signs in as another app and never reads other apps' credentials.
@MainActor
protocol UsageProvider: AnyObject {
    var id: AccountID { get }
    /// Connects the provider (may open the browser) and returns when it is ready to read usage.
    func signIn() async throws
    func fetch() async throws -> UsageSnapshot
    /// Forgets what Usaige stored for this account. The provider account itself is untouched.
    func signOut()
    /// Who is signed in, to notice the same account being added twice. Compared in memory only; nil when unknown.
    func identity() async -> String?
    /// Undoes an added account: forgets its key, or signs its CLI out and deletes the folder Usaige made for it.
    /// Does nothing to a provider's first account beyond `signOut`.
    func remove() async
}

extension UsageProvider {
    func remove() async { signOut() }
}

enum SignInError: LocalizedError {
    case timedOut
    case notCompleted(String)
    case couldNotOpenBrowser

    var errorDescription: String? {
        switch self {
        case .timedOut: "Sign-in took too long. Click Connect to try again."
        case let .notCompleted(message): message
        case .couldNotOpenBrowser: "Couldn't open your browser."
        }
    }
}

/// Text to show for any error; core errors carry a ready-made message.
func userMessage(_ error: Error) -> String {
    (error as? CoreError)?.message ?? error.localizedDescription
}

extension CoreError {
    /// The core's message (the generated `errorDescription` is a debug dump).
    var message: String {
        switch self {
        case let .SignInRequired(message), let .Network(message), let .Parse(message):
            message
        case let .Http(status, message):
            status >= 500 ? message : "\(message) (HTTP \(status))"
        }
    }

    var needsSignIn: Bool {
        if case .SignInRequired = self { return true }
        return false
    }
}

/// Brings Usaige to the front after a sign-in finishes in the browser.
@MainActor
func bringAppForward() {
    NSApp.activate(ignoringOtherApps: true)
    NSApp.windows.first { $0.isVisible && $0.canBecomeMain }?.makeKeyAndOrderFront(nil)
}

/// Runs `operation`, failing with `SignInError.timedOut` after `seconds`.
func withTimeout<T: Sendable>(
    _ seconds: Double, _ operation: @escaping @Sendable () async throws -> T
) async throws -> T {
    try await withThrowingTaskGroup(of: T.self) { group in
        group.addTask { try await operation() }
        group.addTask {
            try await Task.sleep(for: .seconds(seconds))
            throw SignInError.timedOut
        }
        defer { group.cancelAll() }
        return try await group.next()!
    }
}

// MARK: - Claude (through the user's Claude Code)

/// Claude limits from the user's own Claude Code, which keeps its own sign-in.
/// Usaige only runs `claude`; it never reads Claude's credentials.
@MainActor
final class ClaudeProvider: UsageProvider {
    let id: AccountID
    private let account: CLIAccount

    init(_ id: AccountID) {
        self.id = id
        account = CLIAccount(id)
    }

    /// Signed in already → done. Otherwise runs Claude Code's own `claude auth login`, which opens the browser.
    func signIn() async throws {
        let claude = try await ClaudeCode.executable()
        try account.prepare()
        if await isSignedIn(claude) { return }
        // Keep stdin open: Claude Code can also ask for a pasted code there.
        _ = try await Command.run(claude, claudeCodeLoginArgs(), input: "", environment: account.environment, timeout: 300)
        guard await isSignedIn(claude) else {
            throw SignInError.notCompleted("Claude Code sign-in wasn't completed.")
        }
    }

    func fetch() async throws -> UsageSnapshot {
        let claude = try await ClaudeCode.executable()
        do {
            let result = try await Command.run(
                claude, claudeCodeUsageArgs(), input: claudeCodeUsageInput(),
                workingDirectory: ClaudeCode.workingDirectory, environment: account.environment, timeout: 45,
                isDone: { claudeCodeUsageComplete(stdout: $0) }
            )
            return try claudeCodeParseUsage(stdout: result.stdout)
        } catch {
            // No answer: say "signed out" when that is the reason.
            if await !isSignedIn(claude) {
                throw CoreError.SignInRequired(message: "Claude Code is signed out. Click Connect to sign in.")
            }
            throw error
        }
    }

    /// Nothing to forget: Usaige stores no Claude credentials. Claude Code stays signed in.
    func signOut() {}

    func identity() async -> String? {
        guard let claude = try? await ClaudeCode.executable(), let result = await status(claude) else { return nil }
        return claudeCodeIdentity(stdout: result.stdout)
    }

    func remove() async {
        await account.remove { [account] in
            guard let claude = try? await ClaudeCode.executable() else { return }
            _ = try? await Command.run(claude, claudeCodeLogoutArgs(), environment: account.environment, timeout: 30)
        }
    }

    private func isSignedIn(_ claude: URL) async -> Bool {
        guard let result = await status(claude) else { return false }
        return claudeCodeParseAuthStatus(exitCode: result.exitCode, stdout: result.stdout)
    }

    private func status(_ claude: URL) async -> Command.Result? {
        try? await Command.run(claude, claudeCodeStatusArgs(), environment: account.environment, timeout: 30)
    }
}

/// Where a CLI keeps the sign-in of one account: its own usual place for a provider's first account, a folder
/// Usaige makes for an added one.
@MainActor
struct CLIAccount {
    let folder: URL?
    /// nil: the app's own environment, so the CLI uses the sign-in the user has in the terminal.
    let environment: [String: String]?

    init(_ id: AccountID) {
        guard id.isAdded else {
            folder = nil
            environment = nil
            return
        }
        let folder = SharedStore.accountFolder(id)
        self.folder = folder
        environment = cliAccountEnv(provider: id.provider.rawValue, folder: folder.path)
            .reduce(into: Command.childEnvironment) { $0[$1.name] = $1.value }
    }

    /// Creates the folder (owner-only).
    func prepare() throws {
        guard let folder else { return }
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true,
                                                attributes: [.posixPermissions: 0o700])
    }

    /// Runs the CLI's own sign-out for the folder, then deletes it. Never touches the sign-in in the terminal.
    func remove(signOut: () async -> Void) async {
        guard let folder, FileManager.default.fileExists(atPath: folder.path) else { return }
        await signOut()
        try? FileManager.default.removeItem(at: folder)
    }
}

/// Finding and talking to the user's `claude` program.
enum ClaudeCode {
    /// An empty folder to run in, so no project settings or CLAUDE.md are loaded.
    static var workingDirectory: URL { CLI.emptyFolder("Usaige-claude") }

    @MainActor
    static func executable() async throws -> URL {
        try await CLI.find("claude", missing: "Claude Code isn't installed. Install it from claude.com/claude-code, then click Connect.")
    }
}

/// Finding the user's command-line tools (Claude Code, Codex, Antigravity CLI).
enum CLI {
    struct Missing: LocalizedError {
        var message: String
        var errorDescription: String? { message }
    }

    @MainActor private static var cached: [String: URL] = [:]

    /// An empty, owner-only temp folder to run a tool in.
    static func emptyFolder(_ name: String) -> URL {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent(name, isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true,
                                                 attributes: [.posixPermissions: 0o700])
        return dir
    }

    @MainActor
    static func find(_ name: String, missing: String) async throws -> URL {
        if let url = cached[name], FileManager.default.isExecutableFile(atPath: url.path) { return url }
        guard let found = await locate(name) else { throw Missing(message: missing) }
        cached[name] = found
        return found
    }

    /// Known install locations first, then the user's login shell (`command -v <name>`).
    private static func locate(_ name: String) async -> URL? {
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        let folders = [
            "\(home)/.local/bin", "\(home)/.claude/local", "/opt/homebrew/bin", "/usr/local/bin", "\(home)/.bun/bin",
            "\(home)/.npm-global/bin", "\(home)/.volta/bin", "\(home)/.antigravity/bin",
        ]
        if let path = folders.map({ "\($0)/\(name)" }).first(where: { FileManager.default.isExecutableFile(atPath: $0) }) {
            return URL(fileURLWithPath: path)
        }
        let shell = ProcessInfo.processInfo.environment["SHELL"].flatMap { $0.isEmpty ? nil : $0 } ?? "/bin/zsh"
        guard let result = try? await Command.run(
            URL(fileURLWithPath: shell), ["-ilc", "command -v \(name)"], timeout: 10
        ) else { return nil }
        let path = result.stdout.split(whereSeparator: \.isNewline).map(String.init).last { $0.hasPrefix("/") }
        return path.flatMap { FileManager.default.isExecutableFile(atPath: $0) ? URL(fileURLWithPath: $0) : nil }
    }
}

// MARK: - Codex (through the user's Codex CLI)

/// ChatGPT plan limits from the user's own Codex CLI (`codex app-server`), which keeps its own sign-in.
@MainActor
final class CodexProvider: UsageProvider {
    let id: AccountID
    private let account: CLIAccount
    private static let missing = "Codex isn't installed. Install the Codex CLI, then click Connect."

    init(_ id: AccountID) {
        self.id = id
        account = CLIAccount(id)
    }

    func signIn() async throws {
        let codex = try await CLI.find("codex", missing: Self.missing)
        try account.prepare()
        if await isSignedIn(codex) { return }
        _ = try await Command.run(codex, codexLoginArgs(), input: "", workingDirectory: CLI.emptyFolder("Usaige-codex"),
                                  environment: account.environment, timeout: 300)
        guard await isSignedIn(codex) else { throw SignInError.notCompleted("Codex sign-in wasn't completed.") }
    }

    func fetch() async throws -> UsageSnapshot {
        let codex = try await CLI.find("codex", missing: Self.missing)
        let version = Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "dev"
        do {
            let result = try await Command.run(
                codex, codexUsageArgs(), input: codexUsageInput(version: version),
                workingDirectory: CLI.emptyFolder("Usaige-codex"), environment: account.environment, timeout: 45,
                isDone: { codexUsageComplete(stdout: $0) }
            )
            return try codexParseUsage(stdout: result.stdout)
        } catch {
            if await !isSignedIn(codex) {
                throw CoreError.SignInRequired(message: "Codex is signed out. Click Connect to sign in.")
            }
            throw error
        }
    }

    private func isSignedIn(_ codex: URL) async -> Bool {
        guard let r = try? await Command.run(codex, codexStatusArgs(), environment: account.environment,
                                             includeErrors: true, timeout: 30) else { return false }
        return codexParseLoginStatus(exitCode: r.exitCode, output: r.stdout)
    }

    /// Nothing to forget: Codex keeps its own sign-in.
    func signOut() {}

    /// Codex names the account only in its usage answer. The plan tells a personal plan from a team one.
    func identity() async -> String? {
        guard let s = try? await fetch(), let email = s.account else { return nil }
        return "\(email.lowercased())|\(s.plan ?? "")"
    }

    func remove() async {
        await account.remove { [account] in
            guard let codex = try? await CLI.find("codex", missing: Self.missing) else { return }
            _ = try? await Command.run(codex, codexLogoutArgs(), environment: account.environment, timeout: 30)
        }
    }
}

// MARK: - Gemini (through the user's Antigravity CLI)

/// Google AI plan quotas from the user's own Antigravity CLI (`agy usage --json`), which keeps its own sign-in.
@MainActor
final class GeminiProvider: UsageProvider {
    let id = AccountID(.gemini)
    private static let missing = "Antigravity CLI isn't installed. Install it (1.5.22 or later) and sign in with Google, then click Connect."

    /// Antigravity's sign-in happens in the CLI itself; Connect checks that it answers.
    func signIn() async throws { _ = try await fetch() }

    func fetch() async throws -> UsageSnapshot {
        let agy = try await CLI.find("agy", missing: Self.missing)
        let r = try await Command.run(agy, antigravityUsageArgs(), workingDirectory: CLI.emptyFolder("Usaige-agy"),
                                      includeErrors: true, timeout: 45)
        return try antigravityParseUsage(exitCode: r.exitCode, stdout: r.stdout)
    }

    func signOut() {}

    /// One account only (core `provider_allows_accounts`).
    func identity() async -> String? { nil }
}

// MARK: - Pasted keys (Claude API, OpenAI API, OpenRouter, Copilot, DeepSeek, xAI, ElevenLabs, Higgsfield)

/// Providers read with a key the user pastes into Usaige. The key is Usaige's own copy, in the Keychain
/// (account = the account key); Usaige never reads other apps' keys.
@MainActor
final class KeyProvider: UsageProvider {
    let id: AccountID
    private var provider: ProviderID { id.provider }
    /// The user's monthly budget in cents (Claude API, OpenAI API, Copilot's allowance).
    var budgetCents: () -> Double?

    struct StoredKey: Codable {
        var key: String
        /// Copilot: the GitHub login the token belongs to. xAI: the team the management key is scoped to.
        var login: String?
    }

    init(id: AccountID, budgetCents: @escaping () -> Double?) {
        self.id = id
        self.budgetCents = budgetCents
    }

    var hasKey: Bool { SecretStore.exists(account: id.key) }

    func signIn() async throws {
        throw SignInError.notCompleted("Paste a key to connect \(provider.displayName).")
    }

    /// Checks the key by reading usage with it, then keeps it.
    func connect(key: String) async throws -> UsageSnapshot {
        var stored = StoredKey(key: key.trimmingCharacters(in: .whitespacesAndNewlines))
        let snapshot = try await fetch(with: &stored)
        try SecretStore.save(stored, account: id.key, label: "Usaige – \(provider.displayName) key")
        return snapshot
    }

    func fetch() async throws -> UsageSnapshot {
        guard var stored = SecretStore.load(StoredKey.self, account: id.key) else {
            throw CoreError.SignInRequired(message: "\(provider.displayName) isn't connected. Click Connect.")
        }
        return try await fetch(with: &stored)
    }

    private func fetch(with stored: inout StoredKey) async throws -> UsageSnapshot {
        let key = stored.key
        switch provider {
        case .openrouter:
            let r = await HTTP.send(openrouterKeyRequest(apiKey: key))
            return try openrouterParseKey(status: r.status, body: r.body)
        case .deepseek:
            let r = await HTTP.send(deepseekBalanceRequest(apiKey: key))
            return try deepseekParseBalance(status: r.status, body: r.body)
        case .elevenlabs:
            let r = await HTTP.send(elevenlabsSubscriptionRequest(apiKey: key))
            return try elevenlabsParseSubscription(status: r.status, body: r.body)
        case .xai:
            if stored.login == nil {
                let r = await HTTP.send(xaiValidationRequest(managementKey: key))
                stored.login = try xaiParseTeam(status: r.status, body: r.body)
            }
            let team = stored.login ?? ""
            async let invoice = HTTP.send(xaiInvoiceRequest(managementKey: key, teamId: team))
            async let balance = HTTP.send(xaiBalanceRequest(managementKey: key, teamId: team))
            let (i, b) = await (invoice, balance)
            return try xaiParseUsage(invoiceStatus: i.status, invoiceBody: i.body, balanceStatus: b.status, balanceBody: b.body)
        case .higgsfield:
            guard higgsfieldKeyIsValid(key: key) else {
                throw CoreError.SignInRequired(message: "Paste the key as KEY_ID:KEY_SECRET, with the colon.")
            }
            var days: [DailyCost] = []
            var page: String?
            for _ in 0..<5 {
                let r = await HTTP.send(higgsfieldUsageRequest(key: key, page: page))
                let parsed = try higgsfieldParseUsage(status: r.status, body: r.body)
                days += parsed.days
                page = parsed.nextPage
                if page == nil { break }
            }
            return spendSnapshot(provider: provider.rawValue, plan: "API", days: days, budgetCents: budgetCents())
        case .claudeAPI, .openaiAPI:
            var days: [DailyCost] = []
            var page: String?
            for _ in 0..<5 {
                let request = provider == .claudeAPI ? claudeApiCostRequest(adminKey: key, page: page)
                                               : openaiApiCostRequest(adminKey: key, page: page)
                let r = await HTTP.send(request)
                let parsed = provider == .claudeAPI ? try claudeApiParseCost(status: r.status, body: r.body)
                                              : try openaiApiParseCost(status: r.status, body: r.body)
                days += parsed.days
                page = parsed.nextPage
                if page == nil { break }
            }
            return spendSnapshot(provider: provider.rawValue, plan: "Admin key", days: days, budgetCents: budgetCents())
        case .copilot:
            if stored.login == nil {
                let r = await HTTP.send(copilotUserRequest(token: key))
                stored.login = try copilotParseUser(status: r.status, body: r.body)
            }
            let r = await HTTP.send(try copilotUsageRequest(token: key, login: stored.login ?? ""))
            return try copilotParseUsage(status: r.status, body: r.body, allowanceCents: budgetCents())
        default:
            throw SignInError.notCompleted("\(provider.displayName) doesn't use a key.")
        }
    }

    /// Forgets Usaige's copy of the key. The key itself stays valid until it is deleted at the provider.
    func signOut() { SecretStore.delete(account: id.key) }

    /// Copilot and xAI: the login or team, which two different keys can share. Others: the key itself.
    func identity() async -> String? {
        SecretStore.load(StoredKey.self, account: id.key).map { $0.login?.lowercased() ?? $0.key }
    }
}

// MARK: - Cursor (Cursor's SDK login → Usaige's own API key)

/// Cursor plan and on-demand usage. Sign-in follows Cursor's SDK login: the browser
/// login creates an API key named "Usaige (<Mac name>)", visible and revocable in the Cursor dashboard.
@MainActor
final class CursorProvider: UsageProvider {
    let id: AccountID
    /// Cursor's SDK default.
    private static let keyLifetime: TimeInterval = 90 * 24 * 3600

    struct StoredKey: Codable {
        var apiKey: String
        var expiresAt: Date
        var email: String?
    }

    init(_ id: AccountID) { self.id = id }

    func signIn() async throws {
        let pkce = PKCE()
        let uuid = UUID().uuidString.lowercased()
        let url = try cursorLoginUrl(uuid: uuid, codeChallenge: pkce.challenge)
        guard let page = URL(string: url), NSWorkspace.shared.open(page) else { throw SignInError.couldNotOpenBrowser }

        // Poll like the SDK: 1 s, growing to 10 s between tries.
        var delay = 1.0
        var sessionToken: String?
        while sessionToken == nil {
            try await Task.sleep(for: .seconds(delay))
            delay = min(delay * 1.2, 10)
            let r = await HTTP.send(cursorPollRequest(uuid: uuid, codeVerifier: pkce.verifier))
            if r.status == 0 { continue } // offline for a moment
            sessionToken = try cursorParsePoll(status: r.status, body: r.body)
        }

        // Use the one-time session token once: create Usaige's key and read the email, then drop it.
        let expiresAt = Date().addingTimeInterval(Self.keyLifetime)
        let computer = SCDynamicStoreCopyComputerName(nil, nil) as String? ?? "Mac"
        let name = "Usaige (\(computer))"
        let created = await HTTP.send(cursorCreateKeyRequest(
            sessionToken: sessionToken!, name: name, expiresAtMs: Int64(expiresAt.timeIntervalSince1970 * 1000)
        ))
        let apiKey = try cursorParseCreateKey(status: created.status, body: created.body)
        let me = await HTTP.send(cursorMeRequest(token: sessionToken!))
        try SecretStore.save(
            StoredKey(apiKey: apiKey, expiresAt: expiresAt, email: cursorParseMe(status: me.status, body: me.body)),
            account: id.key, label: "Usaige – Cursor API key"
        )
    }

    func fetch() async throws -> UsageSnapshot {
        guard let key = SecretStore.load(StoredKey.self, account: id.key) else {
            throw CoreError.SignInRequired(message: "Cursor isn't connected. Click Connect.")
        }
        let exchange = await HTTP.send(cursorExchangeRequest(apiKey: key.apiKey))
        let token = try cursorParseExchange(status: exchange.status, body: exchange.body)
        let usage = await HTTP.send(cursorPeriodUsageRequest(token: token))
        var snapshot = try cursorParsePeriodUsage(status: usage.status, body: usage.body)
        let plan = await HTTP.send(cursorPlanInfoRequest(token: token))
        snapshot.plan = cursorParsePlanInfo(status: plan.status, body: plan.body)
        snapshot.account = key.email
        return snapshot
    }

    /// Forgets the key locally. It stays listed in the Cursor dashboard until it expires or is deleted there.
    func signOut() { SecretStore.delete(account: id.key) }

    func identity() async -> String? { SecretStore.load(StoredKey.self, account: id.key)?.email?.lowercased() }
}

/// PKCE (RFC 7636) verifier and S256 challenge, new for every sign-in.
struct PKCE {
    let verifier: String
    let challenge: String

    init() {
        var bytes = [UInt8](repeating: 0, count: 32)
        precondition(SecRandomCopyBytes(kSecRandomDefault, bytes.count, &bytes) == errSecSuccess)
        verifier = Data(bytes).base64URL
        challenge = Data(SHA256.hash(data: Data(verifier.utf8))).base64URL
    }
}

extension Data {
    var base64URL: String {
        base64EncodedString()
            .replacingOccurrences(of: "+", with: "-")
            .replacingOccurrences(of: "/", with: "_")
            .replacingOccurrences(of: "=", with: "")
    }
}
