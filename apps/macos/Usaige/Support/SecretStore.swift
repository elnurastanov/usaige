import Foundation
import Security

/// Usaige's own secrets in the Keychain: the Cursor API keys Usaige created and the keys the user pasted, one item per
/// account (service `app.usaige`; debug builds have their own, `app.usaige.debug`).
/// Usaige never reads other apps' Keychain items.
enum SecretStore {
    private static let service = Bundle.main.bundleIdentifier ?? "app.usaige"

    static func load<T: Decodable>(_ type: T.Type, account: String) -> T? {
        var query = base(account)
        query[kSecReturnData as String] = true
        query[kSecMatchLimit as String] = kSecMatchLimitOne
        var item: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &item) == errSecSuccess, let data = item as? Data else {
            return nil
        }
        return try? JSONDecoder().decode(T.self, from: data)
    }

    /// True when an item exists. Reads attributes only, so it never asks for Keychain access.
    static func exists(account: String) -> Bool {
        var query = base(account)
        query[kSecReturnAttributes as String] = true
        return SecItemCopyMatching(query as CFDictionary, nil) == errSecSuccess
    }

    static func save<T: Encodable>(_ value: T, account: String, label: String) throws {
        let data = try JSONEncoder().encode(value)
        var status = SecItemUpdate(base(account) as CFDictionary, [kSecValueData as String: data] as CFDictionary)
        if status == errSecItemNotFound {
            var add = base(account)
            add[kSecValueData as String] = data
            add[kSecAttrLabel as String] = label
            add[kSecAttrAccessible as String] = kSecAttrAccessibleAfterFirstUnlockThisDeviceOnly
            status = SecItemAdd(add as CFDictionary, nil)
        }
        guard status == errSecSuccess else {
            throw NSError(domain: NSOSStatusErrorDomain, code: Int(status), userInfo: [
                NSLocalizedDescriptionKey: "Couldn't save to the Keychain (\(status)).",
            ])
        }
    }

    static func delete(account: String) {
        SecItemDelete(base(account) as CFDictionary)
    }

    private static func base(_ account: String) -> [String: Any] {
        [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: service,
            kSecAttrAccount as String: account,
        ]
    }
}
