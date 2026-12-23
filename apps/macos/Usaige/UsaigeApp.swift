import AppKit
import Combine
import SwiftUI
import UserNotifications

/// Usaige keeps running in the background: closing the window only hides it (the Dock icon goes away too), the
/// menu bar item and the 5-minute refresh keep working, and opening the app again shows the window.
/// The window and the menu bar item are AppKit so the item can have a right-click menu (Open / Quit).
@main
struct UsaigeApp: App {
    @NSApplicationDelegateAdaptor(AppDelegate.self) private var delegate

    var body: some Scene {
        // No SwiftUI windows; AppDelegate owns them.
        SwiftUI.Settings { EmptyView() }
            .commands { CommandGroup(replacing: .appSettings) {} }
    }
}

@MainActor
final class AppDelegate: NSObject, NSApplicationDelegate, UNUserNotificationCenterDelegate {
    private var model: AppModel!
    private var window: MainWindow!
    private var statusItem: StatusItemController!
    /// Started by macOS at login: stay in the background (menu bar, widgets, refresh), no window.
    private var launchedAtLogin = false

    func applicationWillFinishLaunching(_ notification: Notification) {
        launchedAtLogin = LoginItem.launchedAtLogin
        if launchedAtLogin { NSApp.setActivationPolicy(.accessory) } // no Dock icon until the window opens
    }

    func applicationDidFinishLaunching(_ notification: Notification) {
        UNUserNotificationCenter.current().delegate = self
        model = AppModel()
        window = MainWindow(model: model)
        statusItem = StatusItemController(model: model, openApp: { [weak self] provider in
            self?.window.show()
            if let provider { self?.model.focusedProvider = provider }
        })
        if !launchedAtLogin { window.show() }
        if model.alertsEnabled && ProcessInfo.processInfo.environment["USAIGE_SNAPSHOT_DIR"] == nil {
            Notifier.requestPermission()
        }
        #if DEBUG
        if let dir = ProcessInfo.processInfo.environment["USAIGE_SNAPSHOT_DIR"] {
            if let focus = ProcessInfo.processInfo.environment["USAIGE_SNAPSHOT_FOCUS"].flatMap(AccountID.init(key:)) {
                DispatchQueue.main.asyncAfter(deadline: .now() + 2) { [self] in model.focusedProvider = focus }
            }
            // `USAIGE_SNAPSHOT_METRIC=anthropic=weekly`: with that main metric chosen.
            if let choice = ProcessInfo.processInfo.environment["USAIGE_SNAPSHOT_METRIC"]?.split(separator: "="),
               choice.count == 2, let id = AccountID(key: String(choice[0])) {
                DispatchQueue.main.asyncAfter(deadline: .now() + 2) { [self] in model.setMainMeter(id, String(choice[1])) }
            }
            DispatchQueue.main.asyncAfter(deadline: .now() + 3) { [self] in
                Snapshot.save(statusItem.button, to: URL(fileURLWithPath: dir).appendingPathComponent("menubar.png"))
                Snapshot.writeSheets(model, to: URL(fileURLWithPath: dir))
                Snapshot.write(window.nsWindow, statusItem: statusItem, to: URL(fileURLWithPath: dir))
            }
        }
        #endif
    }

    /// Alerts show as banners even while Usaige is in front.
    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter, willPresent notification: UNNotification
    ) async -> UNNotificationPresentationOptions {
        [.banner, .sound]
    }

    /// A click on an alert opens the menu bar popover (or the window when Usaige isn't in the menu bar).
    nonisolated func userNotificationCenter(
        _ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse
    ) async {
        await MainActor.run {
            if !statusItem.showPopover() { window.show() }
        }
    }

    /// Keep running (menu bar, refresh, widgets) when the window closes.
    func applicationShouldTerminateAfterLastWindowClosed(_ sender: NSApplication) -> Bool { false }

    /// Opening Usaige again (Finder, Spotlight, Dock) shows the window.
    func applicationShouldHandleReopen(_ sender: NSApplication, hasVisibleWindows flag: Bool) -> Bool {
        window.show()
        return true
    }
}

/// The providers window. While it is closed the app has no Dock icon.
@MainActor
final class MainWindow: NSObject, NSWindowDelegate {
    private let model: AppModel
    private var window: NSWindow?
    var nsWindow: NSWindow? { window }

    init(model: AppModel) {
        self.model = model
    }

    func show() {
        if window == nil {
            let host = NSHostingController(rootView: ProvidersView().environmentObject(model))
            let w = NSWindow(contentViewController: host)
            w.title = "Usaige"
            w.styleMask = [.titled, .closable, .miniaturizable, .resizable]
            w.setContentSize(NSSize(width: 560, height: 600))
            w.isReleasedWhenClosed = false
            w.setFrameAutosaveName("UsaigeProviders")
            if !w.setFrameUsingName("UsaigeProviders") { w.center() }
            w.delegate = self
            window = w
        }
        NSApp.setActivationPolicy(.regular)
        window?.makeKeyAndOrderFront(nil)
        NSApp.activate(ignoringOtherApps: true)
    }

    func windowWillClose(_ notification: Notification) {
        // Back to a menu bar-only app until the window is opened again.
        NSApp.setActivationPolicy(.accessory)
    }
}

/// The menu bar item: left click shows usage, right click shows Open Usaige / Quit Usaige.
/// Follows the "Show in menu bar" switch.
@MainActor
final class StatusItemController: NSObject {
    private let model: AppModel
    private let openApp: (AccountID?) -> Void
    private var item: NSStatusItem?
    private let popover = NSPopover()
    private let dot = LimitDot()
    private var cancellables: Set<AnyCancellable> = []

    init(model: AppModel, openApp: @escaping (AccountID?) -> Void) {
        self.model = model
        self.openApp = openApp
        super.init()
        popover.behavior = .transient
        popover.animates = false
        let view = MenuBarView(openProvider: { [weak self] id in
            self?.popover.performClose(nil)
            openApp(id)
        })
        popover.contentViewController = NSHostingController(rootView: view.environmentObject(model))

        // Redraw the ring after model changes (objectWillChange fires before the change lands).
        model.objectWillChange
            .receive(on: RunLoop.main)
            .sink { [weak self] _ in self?.updateIcon() }
            .store(in: &cancellables)
        // The ring shows time left until the reset, so it moves even when usage doesn't.
        Timer.publish(every: 60, on: .main, in: .common)
            .autoconnect()
            .sink { [weak self] _ in self?.updateIcon() }
            .store(in: &cancellables)
        NotificationCenter.default.publisher(for: UserDefaults.didChangeNotification)
            .receive(on: RunLoop.main)
            .sink { [weak self] _ in self?.applyVisibility() }
            .store(in: &cancellables)
        applyVisibility()
    }

    private var shouldShow: Bool {
        UserDefaults.standard.object(forKey: Settings.showInMenuBar) as? Bool ?? true
    }

    private func applyVisibility() {
        if shouldShow, item == nil {
            let item = NSStatusBar.system.statusItem(withLength: NSStatusItem.variableLength)
            item.button?.target = self
            item.button?.action = #selector(clicked(_:))
            item.button?.sendAction(on: [.leftMouseUp, .rightMouseUp])
            self.item = item
            updateIcon()
        } else if !shouldShow, let item {
            popover.performClose(nil)
            NSStatusBar.system.removeStatusItem(item)
            self.item = nil
        }
    }

    private func updateIcon() {
        guard let button = item?.button else { return }
        let usage = model.favoriteState?.usage
        let meter = usage?.primaryMeter
        // After the image: the button gets its size from it.
        defer {
            button.layoutSubtreeIfNeeded()
            dot.show(usage?.nearLimit?.usedPercent, on: button)
        }
        if let meter, let percent = meter.usedPercent,
           let ring = MenuBarIcon.ring(percent: percent, timeLeft: meter.timeLeftFraction()) {
            button.image = ring
            var label = "Usaige, usage \(UsageFormat.percent(percent))"
            if let reset = meter.resetsAt { label += ", resets in \(UsageFormat.countdown(to: reset))" }
            var tip = label.replacingOccurrences(of: "Usaige, usage", with: "Used")
            if let usage, usage.name != nil || usage.chosenMeter != nil {
                // Say which account and which limit the number is about.
                tip = [usage.title, Self.line(meter), usage.nearLimit.map(Self.line)].compactMap { $0 }.joined(separator: "\n")
                label = "Usaige, " + tip.replacingOccurrences(of: "\n", with: ", ")
            }
            button.setAccessibilityLabel(label)
            button.toolTip = tip
        } else {
            let gauge = NSImage(systemSymbolName: "gauge.with.dots.needle.50percent", accessibilityDescription: "Usaige")
            gauge?.isTemplate = true
            button.image = gauge
        }
    }

    /// "Weekly 96%, resets in 1d 6h"
    private static func line(_ meter: StoredMeter) -> String {
        var text = "\(meter.label) \(meter.usedPercent.map { UsageFormat.percent($0) } ?? "–")"
        if let reset = meter.resetsAt { text += ", resets in \(UsageFormat.countdown(to: reset))" }
        return text
    }

    /// For debug snapshots.
    var button: NSStatusBarButton? { item?.button }

    /// Shows the popover under the menu bar item; false when the item is hidden.
    @discardableResult
    func showPopover() -> Bool {
        guard let button = item?.button else { return false }
        if !popover.isShown {
            NSApp.activate(ignoringOtherApps: true)
            popover.show(relativeTo: button.bounds, of: button, preferredEdge: .minY)
            popover.contentViewController?.view.window?.makeKey()
        }
        return true
    }

    @objc private func clicked(_ sender: NSStatusBarButton) {
        let event = NSApp.currentEvent
        let isRightClick = event?.type == .rightMouseUp || event?.modifierFlags.contains(.control) == true
        if isRightClick {
            showMenu()
        } else if popover.isShown {
            popover.performClose(nil)
        } else {
            NSApp.activate(ignoringOtherApps: true)
            popover.show(relativeTo: sender.bounds, of: sender, preferredEdge: .minY)
            popover.contentViewController?.view.window?.makeKey()
        }
    }

    private func showMenu() {
        popover.performClose(nil)
        let menu = NSMenu()
        let open = NSMenuItem(title: "Open Usaige", action: #selector(openFromMenu), keyEquivalent: "")
        open.target = self
        menu.addItem(open)
        menu.addItem(.separator())
        menu.addItem(NSMenuItem(title: "Quit Usaige", action: #selector(NSApplication.terminate(_:)), keyEquivalent: "q"))
        // Attach the menu just for this click, so a left click still opens the usage popover.
        item?.menu = menu
        item?.button?.performClick(nil)
        item?.menu = nil
    }

    @objc private func openFromMenu() { openApp(nil) }

    #if DEBUG
    var popoverWindow: NSWindow? { popover.contentViewController?.view.window }
    #endif
}

/// The dot on the menu bar ring while another limit than the user's main metric is at 80 % (amber) or 95 % (red).
/// A view on top of the button, because the ring is a template image and template images have no colour.
final class LimitDot: NSView {
    private static let size: CGFloat = 6
    private var color = NSColor.clear

    func show(_ percent: Double?, on button: NSStatusBarButton) {
        guard let percent else { return removeFromSuperview() }
        color = percent >= 95 ? .systemRed : .systemOrange
        if superview !== button { button.addSubview(self) }
        // The ring is 18 pt, centred: the dot sits on its top right.
        let up: CGFloat = button.isFlipped ? -1 : 1
        frame = NSRect(x: button.bounds.midX + 7 - Self.size / 2, y: button.bounds.midY + up * 6.5 - Self.size / 2,
                       width: Self.size, height: Self.size)
        autoresizingMask = [.minXMargin, .maxXMargin, .minYMargin, .maxYMargin]
        needsDisplay = true
    }

    override func draw(_ dirtyRect: NSRect) {
        color.setFill()
        NSBezierPath(ovalIn: bounds).fill()
    }

    /// Clicks go to the button.
    override func hitTest(_ point: NSPoint) -> NSView? { nil }
}

/// The menu bar ring for the favorite account's main metric: the ring is the time left until the limit resets
/// (full right after a reset, empty at the reset), the number is the usage percent.
/// Without a known window the ring falls back to the usage percent.
/// Rendered to a template image so it follows the menu bar's light/dark look.
enum MenuBarIcon {
    @MainActor
    static func ring(percent: Double, timeLeft: Double?) -> NSImage? {
        let size: CGFloat = 18
        let line: CGFloat = 2
        let value = Int(min(max(percent, 0), 100).rounded())
        let fill = timeLeft ?? Double(value) / 100
        let content = ZStack {
            Circle().stroke(Color.black.opacity(0.3), lineWidth: line)
            Circle()
                .trim(from: 0, to: CGFloat(fill))
                .stroke(Color.black, style: StrokeStyle(lineWidth: line, lineCap: .round))
                .rotationEffect(.degrees(-90))
            Text("\(value)")
                .font(.system(size: value >= 100 ? 6.5 : 8, weight: .bold, design: .rounded))
                .foregroundStyle(Color.black)
        }
        .padding(line / 2)
        .frame(width: size, height: size)

        let renderer = ImageRenderer(content: content)
        renderer.scale = NSScreen.main?.backingScaleFactor ?? 2
        guard let image = renderer.nsImage else { return nil }
        image.isTemplate = true
        return image
    }
}

#if DEBUG
/// Debug builds only: `USAIGE_SNAPSHOT_DIR=<dir> Usaige --demo` draws the window and the popover into PNGs (the
/// app draws itself, so no screen-recording permission is needed). Used for design reviews.
@MainActor
enum Snapshot {
    static func write(_ window: NSWindow?, statusItem: StatusItemController, to dir: URL) {
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        if let window {
            window.setContentSize(NSSize(width: 560, height: Double(ProcessInfo.processInfo.environment["USAIGE_SNAPSHOT_HEIGHT"] ?? "") ?? 1500))
            window.layoutIfNeeded()
            DispatchQueue.main.asyncAfter(deadline: .now() + 1) {
                save(window.contentView, to: dir.appendingPathComponent("window.png"))
                statusItem.showPopover()
                DispatchQueue.main.asyncAfter(deadline: .now() + 1) {
                    save(statusItem.popoverWindow?.contentView, to: dir.appendingPathComponent("popover.png"))
                    NSApp.terminate(nil)
                }
            }
        }
    }

    /// The account sheets, each on its own.
    static func writeSheets(_ model: AppModel, to dir: URL) {
        try? FileManager.default.createDirectory(at: dir, withIntermediateDirectories: true)
        func sheet(_ name: String, _ view: some View) {
            let host = NSHostingView(rootView: view.environmentObject(model).background(.background))
            let window = NSWindow(contentRect: .zero, styleMask: [.titled], backing: .buffered, defer: false)
            window.isReleasedWhenClosed = false
            window.contentView = host
            window.setContentSize(host.fittingSize)
            window.layoutIfNeeded()
            save(host, to: dir.appendingPathComponent("\(name).png"))
        }
        sheet("add", AddAccountSheet(provider: .anthropic, name: "Side project"))
        sheet("add-taken", AddAccountSheet(provider: .anthropic, name: "work"))
        sheet("add-key", AddAccountSheet(provider: .openaiAPI, name: "Agency"))
        sheet("same", AddAccountSheet(provider: .anthropic, name: "Work", same: .init(email: "you@example.com", existing: "Personal")))
        sheet("rename", RenameSheet(id: AccountID(.anthropic), name: "Personal"))
        for state in model.states where state.id.isAdded { sheet("remove-\(state.provider.rawValue)", RemoveAccountSheet(state: state)) }
    }

    static func save(_ view: NSView?, to url: URL) {
        guard let view, let rep = view.bitmapImageRepForCachingDisplay(in: view.bounds) else { return }
        view.cacheDisplay(in: view.bounds, to: rep)
        try? rep.representation(using: .png, properties: [:])?.write(to: url)
    }
}
#endif
