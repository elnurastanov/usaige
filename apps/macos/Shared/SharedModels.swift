import Foundation
import os
import SwiftUI

/// Providers Usaige knows. The raw value is the core's provider id.
enum ProviderID: String, Codable, CaseIterable, Identifiable, Sendable {
    case anthropic
    case cursor

    var id: String { rawValue }

    var displayName: String {
        switch self {
        case .anthropic: "Anthropic"
        case .cursor: "Cursor"
        }
    }

    /// Brand colour for logos, rings and bars. Cursor's brand is monochrome, so it follows the text colour.
    var brandColor: Color {
        switch self {
        case .anthropic: Color(red: 0xD9 / 255, green: 0x77 / 255, blue: 0x57 / 255) // Claude orange #D97757
        case .cursor: .primary
        }
    }

    /// Logo in `Shared/Assets.xcassets` (template image, tinted by the view).
    var iconName: String {
        switch self {
        case .anthropic: "ProviderAnthropic"
        case .cursor: "ProviderCursor"
        }
    }
}

enum StoredUnit: String, Codable, Sendable {
    case percent, cents, requests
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

/// What the app last knew about one provider. Written to disk so the widget and the next launch can show it.
struct StoredProviderUsage: Codable, Hashable, Identifiable, Sendable {
    var provider: ProviderID
    var plan: String?
    var account: String?
    var meters: [StoredMeter]
    var fetchedAt: Date?
    /// Last refresh error, shown under the provider.
    var error: String?

    var id: ProviderID { provider }

    /// The meter that matters most: Claude's 5-hour session, Cursor's included usage (the core lists it first).
    var primaryMeter: StoredMeter? { meters.first { $0.usedPercent != nil } ?? meters.first }
}

/// The file the app writes and the widget reads.
struct UsagePayload: Codable, Sendable {
    var updatedAt: Date
    var providers: [StoredProviderUsage]
    /// The provider the user starred; shown in the menu bar and the small widget.
    var favorite: ProviderID?

    static let empty = UsagePayload(updatedAt: .distantPast, providers: [])

    /// The starred provider, or the first connected one.
    var favoriteUsage: StoredProviderUsage? {
        providers.first { $0.provider == favorite } ?? providers.first
    }
}

enum SharedStore {
    /// `~/Library/Application Support/Usaige/usage.json` in the *real* home folder, also from the sandboxed widget
    /// (it has a read-only exception for this folder).
    static var directory: URL {
        realHome.appendingPathComponent("Library/Application Support/Usaige", isDirectory: true)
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
