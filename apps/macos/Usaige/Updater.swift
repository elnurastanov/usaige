import AppKit

/// How far "Update now" got with the release the update check found.
enum UpdateStage: Equatable {
    case available
    /// This copy can't update itself, or the release isn't signed: "Open release page".
    case page
    case downloading(done: Int64, total: Int64)
    /// Downloaded and checked. Nothing is installed until the user clicks "Restart to update".
    case ready
    case installing
    case failed(Updater.Problem)

    var isBusy: Bool {
        switch self {
        case .downloading, .installing: true
        default: false
        }
    }
}

/// Installs an update: downloads `Usaige.dmg` of the release, has the core check its signature, and replaces the app
/// where it is. `AppModel` decides when: downloading and installing are two separate clicks, nothing runs on its own.
enum Updater {
    enum Problem: Error, Equatable {
        /// The release has no signed file.
        case missing
        /// The download broke off.
        case stopped
        /// The signature doesn't fit; the file is deleted.
        case tampered
        case notInstalled
    }

    struct Downloaded {
        var file: URL
        var signature: String
        var from: UpdateDownload
    }

    /// Off until it has been tried on more Macs (SPEC.md says what is missing); the button opens the release page.
    /// To try it: `defaults write app.usaige updates.selfInstall -bool true`
    private static let isOnByDefault = false

    /// Whether this copy can replace itself. The others open the release page.
    static var canInstall: Bool {
        let on = UserDefaults.standard.object(forKey: "updates.selfInstall") as? Bool ?? isOnByDefault
        let app = Bundle.main.bundleURL
        let files = FileManager.default
        // Debug builds have another bundle id, so a release never fits them.
        return on && Bundle.main.bundleIdentifier == "app.usaige" && app.pathExtension == "app"
            // Started from a download folder, macOS runs a read-only copy from somewhere else.
            && !app.path.contains("/AppTranslocation/")
            && !isMarkedAsDownloaded(app)
            && files.isWritableFile(atPath: app.path)
            && files.isWritableFile(atPath: app.deletingLastPathComponent().path)
    }

    /// A copy from a browser download keeps macOS's mark, also after "Open Anyway". Whether macOS lets such a copy
    /// replace itself hasn't been tried; install.sh leaves no mark.
    private static func isMarkedAsDownloaded(_ app: URL) -> Bool {
        getxattr(app.path, "com.apple.quarantine", nil, 0, 0, 0) >= 0
    }

    /// Where a download waits for the second click. Only one is kept.
    private static var folder: URL {
        FileManager.default.urls(for: .cachesDirectory, in: .userDomainMask)[0]
            .appendingPathComponent(Bundle.main.bundleIdentifier ?? "app.usaige", isDirectory: true)
            .appendingPathComponent("update", isDirectory: true)
    }

    static func cleanUp() {
        try? FileManager.default.removeItem(at: folder)
    }

    /// Downloads carry no key, so unlike `HTTP` this follows redirects (GitHub sends every download on to its file
    /// host). App Transport Security keeps them on https.
    private static let session: URLSession = {
        let config = URLSessionConfiguration.ephemeral
        config.httpCookieStorage = nil
        config.httpShouldSetCookies = false
        config.urlCache = nil
        config.timeoutIntervalForRequest = 30 // between two pieces; a slow download may take as long as it needs
        return URLSession(configuration: config)
    }()

    /// Downloads the file and checks its signature. Cancelling the task stops it.
    static func fetch(_ from: UpdateDownload,
                      progress: @escaping @Sendable (_ done: Int64, _ total: Int64) -> Void) async throws -> Downloaded {
        cleanUp()
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        // The signature first: a release without one isn't worth downloading.
        let signatureFile = folder.appendingPathComponent("signature")
        try await download(from.signatureUrl, to: signatureFile, maxBytes: 64 * 1024, progress: { _, _ in })
        guard let signature = try? String(contentsOf: signatureFile, encoding: .utf8) else { throw Problem.tampered }
        let file = folder.appendingPathComponent(from.fileName)
        try await download(from.url, to: file, maxBytes: Int64(from.maxBytes), progress: progress)
        let update = Downloaded(file: file, signature: signature, from: from)
        try verify(update)
        return update
    }

    private static func download(_ address: String, to file: URL, maxBytes: Int64,
                                 progress: @escaping @Sendable (Int64, Int64) -> Void) async throws {
        guard let url = URL(string: address), url.scheme == "https" else { throw Problem.missing }
        let (temporary, response) = try await session.download(for: URLRequest(url: url),
                                                               delegate: DownloadProgress(progress))
        defer { try? FileManager.default.removeItem(at: temporary) }
        switch (response as? HTTPURLResponse)?.statusCode {
        case 200: break
        case 404: throw Problem.missing
        default: throw Problem.stopped
        }
        let size = try FileManager.default.attributesOfItem(atPath: temporary.path)[.size] as? Int64 ?? 0
        guard size <= maxBytes else { throw Problem.stopped }
        try FileManager.default.moveItem(at: temporary, to: file)
    }

    private static func verify(_ update: Downloaded) throws {
        do {
            try updateVerify(file: Data(contentsOf: update.file), signature: update.signature, download: update.from)
        } catch {
            try? FileManager.default.removeItem(at: update.file)
            throw Problem.tampered
        }
    }

    /// Replaces this app with the downloaded one. The running copy goes on until `restart`.
    static func install(_ update: Downloaded) async throws {
        try verify(update) // again: it may have been waiting on the disk for days
        let mount = folder.appendingPathComponent("mount", isDirectory: true)
        do {
            try FileManager.default.createDirectory(at: mount, withIntermediateDirectories: true)
            try await run("/usr/bin/hdiutil", ["attach", update.file.path, "-nobrowse", "-readonly", "-noautoopen",
                                               "-mountpoint", mount.path, "-quiet"])
        } catch {
            throw Problem.notInstalled
        }
        do {
            try await replace(with: mount.appendingPathComponent("Usaige.app", isDirectory: true),
                              version: update.from.version)
        } catch {
            try? await run("/usr/bin/hdiutil", ["detach", mount.path, "-force", "-quiet"])
            throw Problem.notInstalled
        }
        try? await run("/usr/bin/hdiutil", ["detach", mount.path, "-force", "-quiet"])
    }

    private static func replace(with new: URL, version: String) async throws {
        let app = Bundle.main.bundleURL
        let files = FileManager.default
        // On the app's own disk, so the exchange at the end is one step.
        let staging = try files.url(for: .itemReplacementDirectory, in: .userDomainMask, appropriateFor: app, create: true)
        defer { try? files.removeItem(at: staging) }
        let copy = staging.appendingPathComponent(app.lastPathComponent, isDirectory: true)
        try await run("/usr/bin/ditto", [new.path, copy.path])
        try await run("/usr/bin/codesign", ["--verify", "--deep", "--strict", copy.path])
        let info = NSDictionary(contentsOf: copy.appendingPathComponent("Contents/Info.plist"))
        guard info?["CFBundleIdentifier"] as? String == Bundle.main.bundleIdentifier,
              info?["CFBundleShortVersionString"] as? String == version else { throw Problem.notInstalled }
        _ = try files.replaceItemAt(app, withItemAt: copy, options: .usingNewMetadataOnly)
    }

    private static func run(_ program: String, _ arguments: [String]) async throws {
        let result = try await Command.run(URL(fileURLWithPath: program), arguments, timeout: 120)
        guard result.exitCode == 0 else { throw Problem.notInstalled }
    }

    /// Quits, and opens the app again once this copy is gone (after 20 seconds at most).
    @MainActor
    static func restart() {
        let wait = """
        n=0
        while kill -0 "$1" 2>/dev/null && [ "$n" -lt 100 ]; do sleep 0.2; n=$((n + 1)); done
        exec /usr/bin/open "$2"
        """
        let shell = Process()
        shell.executableURL = URL(fileURLWithPath: "/bin/sh")
        shell.arguments = ["-c", wait, "sh", String(ProcessInfo.processInfo.processIdentifier), Bundle.main.bundleURL.path]
        shell.standardInput = FileHandle.nullDevice
        shell.standardOutput = FileHandle.nullDevice
        shell.standardError = FileHandle.nullDevice
        try? shell.run()
        NSApp.terminate(nil)
    }
}

/// Reports how much of a download has arrived.
private final class DownloadProgress: NSObject, URLSessionTaskDelegate, @unchecked Sendable {
    private let report: @Sendable (Int64, Int64) -> Void
    private var observation: NSKeyValueObservation?

    init(_ report: @escaping @Sendable (Int64, Int64) -> Void) {
        self.report = report
    }

    func urlSession(_ session: URLSession, didCreateTask task: URLSessionTask) {
        observation = task.observe(\.countOfBytesReceived) { [report] task, _ in
            report(task.countOfBytesReceived, task.countOfBytesExpectedToReceive)
        }
    }
}

/// What the update button and the texts next to it say, in the window and in the menu bar popover.
struct UpdateCopy {
    enum Action { case openPage, download, install }

    var button: String
    /// In the popover, where there is less room.
    var shortButton: String?
    /// nil: the button can't be clicked now.
    var action: Action?
    /// Next to "Check for updates".
    var status: String
    /// The link after it, to the release page.
    var link: String?
    var isError = false
    /// In the popover.
    var line: String

    init(version: String, current: String, stage: UpdateStage) {
        switch stage {
        case .available:
            button = "Update now"
            action = .download
            status = "\(version) is available"
            link = "What's new"
            line = "Usaige \(version) is available"
        case .page:
            button = "Open release page"
            action = .openPage
            status = "\(version) is available"
            line = "Usaige \(version) is available"
        case let .downloading(done, total):
            let percent = UpdateCopy.percent(done, total)
            button = percent.map { "Downloading \($0)%" } ?? "Downloading"
            status = "Downloading \(version)"
            if total > 0 {
                status += String(format: " · %.1f of %.1f MB", Double(done) / 1e6, Double(total) / 1e6)
            }
            line = "Downloading \(version)"
        case .ready:
            button = "Restart to update"
            shortButton = "Restart"
            action = .install
            // The app's signature changes with every version, so macOS asks again for the keys Usaige keeps.
            status = "\(version) is ready · macOS may ask for Keychain access"
            line = "Usaige \(version) is ready"
        case .installing:
            button = "Installing"
            status = "Installing \(version)…"
            line = "Installing \(version)…"
        case let .failed(problem):
            button = "Try again"
            action = .download
            link = "Open release page"
            isError = true
            switch problem {
            case .tampered:
                status = "Failed the safety check, so it was deleted"
                line = "Update failed the safety check"
            case .notInstalled:
                status = "Couldn't install \(version). You still have \(current)"
                line = "Couldn't install \(version)"
            case .stopped, .missing:
                status = "Download stopped"
                line = "Download stopped"
            }
        }
    }

    /// nil while the size isn't known.
    static func percent(_ done: Int64, _ total: Int64) -> Int? {
        total > 0 ? Int(done * 100 / total) : nil
    }
}
