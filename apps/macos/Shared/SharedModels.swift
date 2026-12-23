import Foundation
import os
import SwiftUI

/// Providers Usaige knows. The raw value is the core's provider id. Order = order of the cards.
enum ProviderID: String, Codable, CaseIterable, Identifiable, Sendable {
    // Subscriptions: plan limits, read through the provider's own tool or login.
    case anthropic
    case cursor
    case codex
    case copilot
    case gemini
    case elevenlabs
    // Pay-as-you-go: spend, read with a key the user pastes.
    case openrouter
    case claudeAPI = "claude_api"
    case openaiAPI = "openai_api"
    case deepseek
    case xai
    case higgsfield

    var id: String { rawValue }

    var displayName: String {
        switch self {
        case .anthropic: "Claude"
        case .cursor: "Cursor"
        case .codex: "Codex"
        case .copilot: "Copilot"
        case .gemini: "Gemini"
        case .openrouter: "OpenRouter"
        case .claudeAPI: "Claude API"
        case .openaiAPI: "OpenAI API"
        case .elevenlabs: "ElevenLabs"
        case .deepseek: "DeepSeek"
        case .xai: "xAI"
        case .higgsfield: "Higgsfield"
        }
    }

    /// Pay-as-you-go cards are listed under their own heading and connect with a pasted key.
    var isPayAsYouGo: Bool {
        switch self {
        case .openrouter, .claudeAPI, .openaiAPI, .deepseek, .xai, .higgsfield: true
        default: false
        }
    }

    /// Connects with a key or token the user pastes (Copilot too: a GitHub token).
    var usesPastedKey: Bool { isPayAsYouGo || self == .copilot || self == .elevenlabs }

    /// Whether the card offers a budget (OpenRouter's own key limit plays that part).
    var hasBudget: Bool {
        switch self {
        case .claudeAPI, .openaiAPI, .copilot, .higgsfield: true
        default: false
        }
    }

    /// Brand colour for logos, rings and bars. Monochrome brands follow the text colour.
    var brandColor: Color {
        switch self {
        case .anthropic, .claudeAPI: Color(red: 0xD9 / 255, green: 0x77 / 255, blue: 0x57 / 255) // Claude orange #D97757
        case .cursor, .codex, .openaiAPI, .xai, .elevenlabs, .higgsfield: .primary
        case .copilot: Color(red: 0x6E / 255, green: 0x40 / 255, blue: 0xC9 / 255) // #6E40C9
        case .gemini: Color(red: 0x1A / 255, green: 0x73 / 255, blue: 0xE8 / 255) // #1A73E8
        case .openrouter: Color(red: 0x52 / 255, green: 0x54 / 255, blue: 0xD8 / 255) // #5254D8
        case .deepseek: Color(red: 0x4D / 255, green: 0x6B / 255, blue: 0xFE / 255) // #4D6BFE
        }
    }

    /// Logo in `Shared/Assets.xcassets` (template image, tinted by the view).
    var iconName: String {
        switch self {
        case .anthropic, .claudeAPI: "ProviderAnthropic"
        case .cursor: "ProviderCursor"
        case .codex, .openaiAPI: "ProviderOpenAI"
        case .copilot: "ProviderCopilot"
        case .gemini: "ProviderGemini"
        case .openrouter: "ProviderOpenRouter"
        case .deepseek: "ProviderDeepSeek"
        case .xai: "ProviderXAI"
        case .elevenlabs: "ProviderElevenLabs"
        case .higgsfield: "ProviderHiggsfield"
        }
    }
}

/// One account of a provider. The first account's key is the provider id, so everything saved before there were
/// several accounts still belongs to it; added ones have a key like `anthropic-3f9a1c2b` (core `new_account_key`).
struct AccountID: Hashable, Codable, Identifiable, Sendable {
    let key: String
    let provider: ProviderID

    /// The provider's first account.
    init(_ provider: ProviderID) {
        key = provider.rawValue
        self.provider = provider
    }

    init?(key: String) {
        let parts = key.split(separator: "-", maxSplits: 1, omittingEmptySubsequences: false)
        // The key names a folder and saved settings: only letters and digits after the provider.
        guard let provider = parts.first.flatMap({ ProviderID(rawValue: String($0)) }),
              parts.count == 1 || !parts[1].isEmpty && parts[1].allSatisfy({ $0.isASCII && ($0.isLetter || $0.isNumber) })
        else { return nil }
        self.key = key
        self.provider = provider
    }

    init(from decoder: Decoder) throws {
        let text = try decoder.singleValueContainer().decode(String.self)
        guard let id = AccountID(key: text) else {
            throw DecodingError.dataCorrupted(.init(codingPath: decoder.codingPath, debugDescription: "Unknown account"))
        }
        self = id
    }

    func encode(to encoder: Encoder) throws {
        var c = encoder.singleValueContainer()
        try c.encode(key)
    }

    var id: String { key }
    /// Added in Usaige next to the provider's first account.
    var isAdded: Bool { key != provider.rawValue }
}

enum StoredUnit: String, Codable, Sendable {
    case percent, cents, requests, balance
}

struct StoredMeter: Codable, Hashable, Identifiable, Sendable {
    var id: String
    var label: String
    var usedPercent: Double?
    var used: Double?
    var limit: Double?
    var unit: StoredUnit
    var resetsAt: Date?
    /// Length of the window that ends at `resetsAt` (5 h, 7 days, the billing cycle); nil when unknown.
    var windowSeconds: TimeInterval? = nil

    /// Share of the window still to go before the reset, 0…1. nil when the window or reset time is unknown.
    func timeLeftFraction(now: Date = .now) -> Double? {
        guard let resetsAt, let windowSeconds, windowSeconds > 0 else { return nil }
        return min(max(resetsAt.timeIntervalSince(now) / windowSeconds, 0), 1)
    }
}

/// What the app last knew about one account. Written to disk so the widget and the next launch can show it.
struct StoredProviderUsage: Codable, Hashable, Identifiable, Sendable {
    var provider: ProviderID
    var plan: String?
    var account: String?
    var meters: [StoredMeter]
    var fetchedAt: Date?
    /// Last refresh error, shown under the provider.
    var error: String?
    /// Added accounts only; nil is the provider's first account.
    var accountKey: String? = nil
    /// The user's name for the account ("Work").
    var name: String? = nil
    /// The id of the meter the user chose as the main one; nil is Automatic.
    var mainMeterID: String? = nil

    var accountID: AccountID { accountKey.flatMap(AccountID.init(key:)) ?? AccountID(provider) }
    var id: AccountID { accountID }

    /// "Claude", or "Claude Work" when the account has a name.
    var title: String { [provider.displayName, name].compactMap { $0 }.joined(separator: " ") }

    /// Automatic: Claude's 5-hour session, Cursor's included usage, this month's spend (the core lists it first).
    var automaticMeter: StoredMeter? { meters.first { $0.usedPercent != nil } ?? meters.first }

    /// The meter the user chose. nil on Automatic, also while the provider doesn't report the chosen one.
    var chosenMeter: StoredMeter? { mainMeterID.flatMap { id in meters.first { $0.id == id } } }

    /// The main metric: menu bar, ring, small widget.
    var primaryMeter: StoredMeter? { chosenMeter ?? automaticMeter }

    /// Every meter, the chosen one first.
    var orderedMeters: [StoredMeter] {
        guard let chosenMeter else { return meters }
        return [chosenMeter] + meters.filter { $0.id != chosenMeter.id }
    }

    /// For one-line rows: the chosen meter; on Automatic the one closest to its limit.
    var rowMeter: StoredMeter? { chosenMeter ?? Self.fullest(meters) ?? automaticMeter }

    /// With a chosen meter: the fullest of the others, once it reaches the first alert level (80 %).
    var nearLimit: StoredMeter? {
        guard chosenMeter != nil, let other = fullestOther, (other.usedPercent ?? 0) >= 80 else { return nil }
        return other
    }

    /// Under the main meter in the small widget: the next one, or with a chosen meter the fullest other one.
    var secondMeter: StoredMeter? {
        let others = meters.filter { $0.id != primaryMeter?.id }
        return chosenMeter == nil ? others.first : fullestOther ?? others.first
    }

    private var fullestOther: StoredMeter? { Self.fullest(meters.filter { $0.id != primaryMeter?.id }) }

    private static func fullest(_ meters: [StoredMeter]) -> StoredMeter? {
        meters.filter { $0.usedPercent != nil }.max { ($0.usedPercent ?? 0) < ($1.usedPercent ?? 0) }
    }
}

/// The file the app writes and the widget reads.
struct UsagePayload: Codable, Sendable {
    var updatedAt: Date
    var providers: [StoredProviderUsage]
    /// The provider of the account the user starred; shown in the menu bar and the small widget.
    var favorite: ProviderID?
    /// The starred account itself (missing in files from before accounts).
    var favoriteAccount: AccountID?

    static let empty = UsagePayload(updatedAt: .distantPast, providers: [])

    /// The starred account, or the first connected one.
    var favoriteUsage: StoredProviderUsage? {
        providers.first { $0.accountID == favoriteAccount } ?? providers.first { $0.provider == favorite } ?? providers.first
    }
}

enum SharedStore {
    /// `~/Library/Application Support/Usaige/usage.json` in the *real* home folder, also from the sandboxed widget
    /// (it has a read-only exception for this folder). Debug builds use `Usaige Debug`, so trying one never touches
    /// the installed app's data (`UsaigeDataFolder` in Info.plist, set per configuration in project.yml).
    static var directory: URL {
        let folder = Bundle.main.object(forInfoDictionaryKey: "UsaigeDataFolder") as? String ?? "Usaige"
        return realHome.appendingPathComponent("Library/Application Support/\(folder)", isDirectory: true)
    }

    /// The sign-in folder of an added Claude or Codex account. The CLI keeps its own files there; Usaige only
    /// creates and deletes the folder.
    static func accountFolder(_ id: AccountID) -> URL {
        directory.appendingPathComponent("accounts", isDirectory: true).appendingPathComponent(id.key, isDirectory: true)
    }

    static var fileURL: URL { directory.appendingPathComponent("usage.json") }

    static var realHome: URL {
        if let pw = getpwuid(getuid()), let dir = pw.pointee.pw_dir {
            return URL(fileURLWithPath: String(cString: dir), isDirectory: true)
        }
        return FileManager.default.homeDirectoryForCurrentUser
    }

    enum LoadError: Error { case unreadable(String), undecodable(String) }

    static func load() -> UsagePayload { (try? loadChecked()) ?? .empty }

    /// Like `load()`, but says why nothing could be read (missing file → empty payload, not an error).
    static func loadChecked() throws -> UsagePayload {
        let data: Data
        do {
            data = try Data(contentsOf: fileURL)
        } catch let error as CocoaError where error.code == .fileReadNoSuchFile {
            return .empty
        } catch {
            log.error("Can't read \(fileURL.path, privacy: .public): \(error.localizedDescription, privacy: .public)")
            throw LoadError.unreadable(error.localizedDescription)
        }
        do {
            return try decoder.decode(UsagePayload.self, from: data)
        } catch {
            log.error("Can't decode usage file: \(String(describing: error), privacy: .public)")
            throw LoadError.undecodable(String(describing: error))
        }
    }

    private static let log = Logger(subsystem: "app.usaige", category: "store")

    static func save(_ payload: UsagePayload) throws {
        // Owner-only: the file holds the account email and usage numbers.
        try FileManager.default.createDirectory(
            at: directory, withIntermediateDirectories: true, attributes: [.posixPermissions: 0o700]
        )
        try? FileManager.default.setAttributes([.posixPermissions: 0o700], ofItemAtPath: directory.path)
        let data = try encoder.encode(payload)
        try data.write(to: fileURL, options: .atomic)
        try FileManager.default.setAttributes([.posixPermissions: 0o600], ofItemAtPath: fileURL.path)
    }

    private static let encoder: JSONEncoder = {
        let e = JSONEncoder()
        e.dateEncodingStrategy = .iso8601
        e.outputFormatting = [.prettyPrinted, .sortedKeys]
        return e
    }()

    private static let decoder: JSONDecoder = {
        let d = JSONDecoder()
        d.dateDecodingStrategy = .iso8601
        return d
    }()
}
