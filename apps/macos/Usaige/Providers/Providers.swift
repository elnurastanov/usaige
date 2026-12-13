import AppKit
import CryptoKit
import Foundation
import SystemConfiguration

/// A provider Usaige can show usage for.
///
/// Rules (SPEC §5): Usaige never signs in as another app and never reads other apps' credentials.
@MainActor
protocol UsageProvider: AnyObject {
    var id: ProviderID { get }
    /// Connects the provider (may open the browser) and returns when it is ready to read usage.
    func signIn() async throws
    func fetch() async throws -> UsageSnapshot
    /// Forgets what Usaige stored for this provider. The provider account itself is untouched.
    func signOut()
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
            "The provider answered HTTP \(status). \(message)"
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
    let id = ProviderID.anthropic

    /// Signed in already → done. Otherwise runs Claude Code's own `claude auth login`, which opens the browser.
    func signIn() async throws {
        let claude = try await ClaudeCode.executable()
        if await ClaudeCode.isSignedIn(claude) { return }
        // Keep stdin open: Claude Code can also ask for a pasted code there.
        _ = try await Command.run(claude, claudeCodeLoginArgs(), input: "", timeout: 300)
        guard await ClaudeCode.isSignedIn(claude) else {
            throw SignInError.notCompleted("Claude Code sign-in wasn't completed.")
        }
    }

    func fetch() async throws -> UsageSnapshot {
        let claude = try await ClaudeCode.executable()
        do {
            let result = try await Command.run(
                claude, claudeCodeUsageArgs(), input: claudeCodeUsageInput(),
                workingDirectory: ClaudeCode.workingDirectory, timeout: 45,
                isDone: { claudeCodeUsageComplete(stdout: $0) }
            )
            return try claudeCodeParseUsage(stdout: result.stdout)
        } catch {
            // No answer: say "signed out" when that is the reason.
            if await !ClaudeCode.isSignedIn(claude) {
                throw CoreError.SignInRequired(message: "Claude Code is signed out. Click Connect to sign in.")
            }
            throw error
        }
    }

    /// Nothing to forget: Usaige stores no Claude credentials. Claude Code stays signed in.
    func signOut() {}
}

/// Finding and talking to the user's `claude` program.
enum ClaudeCode {
    enum Failure: LocalizedError {
        case notInstalled
        var errorDescription: String? {
            "Claude Code isn't installed. Install it from claude.com/claude-code, then click Connect."
        }
    }

    /// An empty folder to run in, so no project settings or CLAUDE.md are loaded.
    static var workingDirectory: URL {
        let dir = FileManager.default.temporaryDirectory.appendingPathComponent("Usaige-claude", isDirectory: true)
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true,
                                                 attributes: [.posixPermissions: 0o700])
        return dir
    }

    private static var cached: URL?

    @MainActor
    static func executable() async throws -> URL {
        if let cached, FileManager.default.isExecutableFile(atPath: cached.path) { return cached }
        guard let found = await locate() else { throw Failure.notInstalled }
        cached = found
        return found
    }

    static func isSignedIn(_ claude: URL) async -> Bool {
        guard let result = try? await Command.run(claude, claudeCodeStatusArgs(), timeout: 30) else { return false }
        return claudeCodeParseAuthStatus(exitCode: result.exitCode, stdout: result.stdout)
    }

    /// Known install locations first, then the user's login shell (`command -v claude`).
    private static func locate() async -> URL? {
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        let candidates = [
            "\(home)/.local/bin/claude", "\(home)/.claude/local/claude", "/opt/homebrew/bin/claude",
            "/usr/local/bin/claude", "\(home)/.bun/bin/claude", "\(home)/.npm-global/bin/claude",
            "\(home)/.volta/bin/claude",
        ]
        if let path = candidates.first(where: { FileManager.default.isExecutableFile(atPath: $0) }) {
            return URL(fileURLWithPath: path)
        }
        let shell = ProcessInfo.processInfo.environment["SHELL"].flatMap { $0.isEmpty ? nil : $0 } ?? "/bin/zsh"
        guard let result = try? await Command.run(
            URL(fileURLWithPath: shell), ["-ilc", "command -v claude"], timeout: 10
        ) else { return nil }
        let path = result.stdout.split(whereSeparator: \.isNewline).map(String.init).last { $0.hasPrefix("/") }
        return path.flatMap { FileManager.default.isExecutableFile(atPath: $0) ? URL(fileURLWithPath: $0) : nil }
    }
}

// MARK: - Cursor (Cursor's SDK login → Usaige's own API key)

/// Cursor plan and on-demand usage. Sign-in follows Cursor's SDK login: the browser
/// login creates an API key named "Usaige (<Mac name>)", visible and revocable in the Cursor dashboard.
@MainActor
final class CursorProvider: UsageProvider {
    let id = ProviderID.cursor
    private static let account = "cursor"
    /// Cursor's SDK default.
    private static let keyLifetime: TimeInterval = 90 * 24 * 3600

    struct StoredKey: Codable {
        var apiKey: String
        var expiresAt: Date
        var email: String?
    }

    static var hasKey: Bool { SecretStore.exists(account: account) }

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
            account: Self.account, label: "Usaige – Cursor API key"
        )
    }

    func fetch() async throws -> UsageSnapshot {
        guard let key = SecretStore.load(StoredKey.self, account: Self.account) else {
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
    func signOut() { SecretStore.delete(account: Self.account) }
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
