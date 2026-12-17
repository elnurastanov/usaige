import Foundation

/// Runs a command-line program (the user's Claude Code, Codex or Antigravity CLI) and collects its output.
enum Command {
    struct Result {
        var exitCode: Int32
        var stdout: String
    }

    enum Failure: LocalizedError {
        case timedOut
        case couldNotStart(String)

        var errorDescription: String? {
            switch self {
            case .timedOut: "The command took too long."
            case let .couldNotStart(reason): "Couldn't start the command: \(reason)"
            }
        }
    }

    /// Runs `executable`. With `input`, writes it to stdin and keeps stdin open until the program exits (some
    /// programs stop when stdin closes). When `isDone(stdout)` turns true the program is stopped and the output
    /// returned. Cancelling the calling task stops the program.
    static func run(
        _ executable: URL,
        _ arguments: [String],
        input: String? = nil,
        workingDirectory: URL? = nil,
        environment: [String: String]? = nil,
        includeErrors: Bool = false,
        timeout: TimeInterval,
        isDone: (@Sendable (String) -> Bool)? = nil
    ) async throws -> Result {
        let run = Running(executable: executable, arguments: arguments, input: input,
                          workingDirectory: workingDirectory, environment: environment,
                          includeErrors: includeErrors, isDone: isDone)
        return try await withTaskCancellationHandler {
            try await run.start(timeout: timeout)
        } onCancel: {
            run.stop(with: CancellationError())
        }
    }

    /// The environment for child programs: the app's own plus the usual install folders on PATH (apps started
    /// from Finder get a minimal PATH).
    static var childEnvironment: [String: String] {
        var env = ProcessInfo.processInfo.environment
        let home = FileManager.default.homeDirectoryForCurrentUser.path
        let extra = ["\(home)/.local/bin", "/opt/homebrew/bin", "/usr/local/bin"]
        env["PATH"] = (extra + [env["PATH"] ?? "/usr/bin:/bin:/usr/sbin:/sbin"]).joined(separator: ":")
        return env
    }

    /// One run. Finishes when the program has exited and its output is closed (or 1 s after exit, in case a child
    /// process keeps the output open), or right away when it can't start.
    private final class Running: @unchecked Sendable {
        private let process = Process()
        private let stdout = Pipe()
        private let stdin: Pipe?
        private let input: String?
        private let isDone: (@Sendable (String) -> Bool)?
        private let lock = NSLock()
        private var output = Data()
        private var continuation: CheckedContinuation<Result, Error>?
        private var started = false
        private var completed = false
        private var exitCode: Int32?
        private var outputClosed = false
        private var stopError: Error?

        init(executable: URL, arguments: [String], input: String?, workingDirectory: URL?,
             environment: [String: String]?, includeErrors: Bool, isDone: (@Sendable (String) -> Bool)?) {
            process.executableURL = executable
            process.arguments = arguments
            process.currentDirectoryURL = workingDirectory
            process.environment = environment ?? Command.childEnvironment
            process.standardOutput = stdout
            // Some programs print why they failed (not signed in, …) on stderr; callers that parse it ask for it.
            process.standardError = includeErrors ? stdout : FileHandle.nullDevice
            self.input = input
            stdin = input == nil ? nil : Pipe()
            process.standardInput = stdin ?? FileHandle.nullDevice
            self.isDone = isDone
        }

        func start(timeout: TimeInterval) async throws -> Result {
            try await withCheckedThrowingContinuation { cont in
                lock.lock()
                if completed || stopError != nil {
                    let error = stopError ?? CancellationError()
                    completed = true
                    lock.unlock()
                    cont.resume(throwing: error)
                    return
                }
                continuation = cont
                lock.unlock()

                stdout.fileHandleForReading.readabilityHandler = { [weak self] handle in
                    self?.received(handle.availableData)
                }
                process.terminationHandler = { [weak self] process in
                    self?.exited(process.terminationStatus)
                }
                do {
                    try process.run()
                } catch {
                    complete(error: Failure.couldNotStart(error.localizedDescription))
                    return
                }
                lock.lock()
                started = true
                let stoppedWhileStarting = completed || stopError != nil
                lock.unlock()
                if stoppedWhileStarting {
                    process.terminate()
                    return
                }
                if let input, let stdin {
                    stdin.fileHandleForWriting.write(Data(input.utf8))
                }
                DispatchQueue.global().asyncAfter(deadline: .now() + timeout) { [weak self] in
                    self?.stop(with: Failure.timedOut)
                }
            }
        }

        /// Stops the program; the run fails with `error` unless the answer already arrived.
        func stop(with error: Error) {
            lock.lock()
            if completed {
                lock.unlock()
                return
            }
            if stopError == nil { stopError = error }
            let wasStarted = started
            lock.unlock()
            if wasStarted {
                if process.isRunning { process.terminate() }
            } else {
                complete(error: error)
            }
        }

        private func received(_ data: Data) {
            lock.lock()
            if data.isEmpty {
                outputClosed = true
                lock.unlock()
                finishIfReady()
                return
            }
            output.append(data)
            let text = String(decoding: output, as: UTF8.self)
            lock.unlock()
            if let isDone, isDone(text), process.isRunning {
                process.terminate()
            }
        }

        private func exited(_ code: Int32) {
            lock.lock()
            exitCode = code
            lock.unlock()
            finishIfReady()
            DispatchQueue.global().asyncAfter(deadline: .now() + 1) { [weak self] in
                guard let self else { return }
                lock.lock()
                outputClosed = true
                lock.unlock()
                finishIfReady()
            }
        }

        private func finishIfReady() {
            lock.lock()
            guard !completed, let code = exitCode, outputClosed else {
                lock.unlock()
                return
            }
            completed = true
            let cont = continuation
            continuation = nil
            let text = String(decoding: output, as: UTF8.self)
            let error = stopError
            lock.unlock()
            cleanUp()
            // Stopped because the answer arrived (isDone) counts as success.
            if let error, !(isDone?(text) ?? false) {
                cont?.resume(throwing: error)
            } else {
                cont?.resume(returning: Result(exitCode: code, stdout: text))
            }
        }

        private func complete(error: Error) {
            lock.lock()
            guard !completed else {
                lock.unlock()
                return
            }
            completed = true
            let cont = continuation
            continuation = nil
            lock.unlock()
            cleanUp()
            cont?.resume(throwing: error)
        }

        private func cleanUp() {
            stdout.fileHandleForReading.readabilityHandler = nil
            try? stdin?.fileHandleForWriting.close()
        }
    }
}
