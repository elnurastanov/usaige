import AppKit
import ServiceManagement

/// "Open at login" through macOS's own login items (`SMAppService.mainApp`): the user sees and can remove Usaige
/// in System Settings → General → Login Items. Started at login, Usaige stays in the background (menu bar,
/// widgets, refresh) without opening its window.
@MainActor
enum LoginItem {
    enum State: Equatable {
        case off, on
        /// Registered, but the user turned Usaige off in System Settings → Login Items.
        case needsApproval
    }

    static var state: State {
        switch SMAppService.mainApp.status {
        case .enabled: .on
        case .requiresApproval: .needsApproval
        default: .off
        }
    }

    /// Turns it on or off. Throws with a message for the user.
    static func set(_ on: Bool) throws {
        do {
            if on {
                try SMAppService.mainApp.register()
            } else {
                try SMAppService.mainApp.unregister()
            }
        } catch {
            throw LoginItemError(message: on
                ? "macOS didn't add Usaige to your login items. Move Usaige to Applications and try again."
                : "macOS didn't remove Usaige from your login items. Remove it in System Settings → Login Items.")
        }
    }

    static func openSystemSettings() { SMAppService.openSystemSettingsLoginItems() }

    /// True when macOS started Usaige as a login item. Read it in `applicationWillFinishLaunching`, while the
    /// launch event is still current.
    static var launchedAtLogin: Bool {
        guard let event = NSAppleEventManager.shared().currentAppleEvent else { return false }
        return event.eventID == kAEOpenApplication
            && event.paramDescriptor(forKeyword: keyAEPropData)?.enumCodeValue == keyAELaunchedAsLogInItem
    }
}

struct LoginItemError: LocalizedError {
    var message: String
    var errorDescription: String? { message }
}
