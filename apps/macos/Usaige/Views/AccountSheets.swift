import SwiftUI

/// Adds another account of a provider: its name, then the CLI's or Cursor's sign-in in the browser, or a key.
struct AddAccountSheet: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.dismiss) private var dismiss
    var provider: ProviderID
    @State var name = ""
    @State private var key = ""
    @State private var budget = ""
    @State private var error: String?
    @State var same: AppModel.SameAccount?
    @State private var work: Task<Void, Never>?

    private var problem: String? { model.nameProblem(name, for: provider) }
    private var ready: Bool {
        !cleanAccountName(name: name).isEmpty && problem == nil
            && (!provider.usesPastedKey || !key.trimmingCharacters(in: .whitespaces).isEmpty || model.isDemo)
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            if let same { sameAccount(same) } else { form }
        }
        .padding(22)
        .frame(width: 440)
        .onAppear { budget = provider.usesPastedKey ? KeyCopy.of(provider).budgetDefault : "" }
        .onDisappear { work?.cancel() }
    }

    @ViewBuilder private var form: some View {
        let copy = KeyCopy.of(provider)
        SheetTitle(provider: provider, text: "Add \(withArticle(providerName: provider.displayName)) account")
        Text(provider.addAccountIntro).fixedSize(horizontal: false, vertical: true)
        NameField(title: "Name of the new account", name: $name, problem: problem)
            .disabled(work != nil)
        if provider.usesPastedKey {
            VStack(alignment: .leading, spacing: 6) {
                Text(copy.field).fontWeight(.semibold)
                SecureField(copy.placeholder, text: $key).textFieldStyle(.roundedBorder)
                Text("Kept in your Keychain on this Mac and sent only to \(provider.host).").font(.caption).foregroundStyle(.secondary)
            }
            if let title = copy.budgetTitle {
                VStack(alignment: .leading, spacing: 6) {
                    HStack(spacing: 4) {
                        Text(title).fontWeight(.semibold)
                        if provider != .copilot { Text("(optional)").foregroundStyle(.secondary) }
                    }
                    HStack(spacing: 6) {
                        Text("$").foregroundStyle(.secondary)
                        TextField("100", text: $budget).textFieldStyle(.roundedBorder).frame(width: 120)
                    }
                }
            }
        } else {
            Text("Your browser opens next. If it is still signed in to your other account, switch accounts there first.")
                .font(.callout).foregroundStyle(.secondary).fixedSize(horizontal: false, vertical: true)
        }
        if let error {
            Label(error, systemImage: "exclamationmark.triangle.fill")
                .font(.caption).foregroundStyle(.orange).fixedSize(horizontal: false, vertical: true)
        }
        HStack(spacing: 8) {
            Spacer()
            if work != nil {
                ProgressView().controlSize(.small)
                Text(provider.usesPastedKey ? "Checking…" : "Finish in your browser…").font(.callout).foregroundStyle(.secondary)
            }
            Button("Cancel") { work?.cancel(); dismiss() }.keyboardShortcut(.cancelAction)
            Button(provider.usesPastedKey ? "Connect" : "Sign in", action: start)
                .keyboardShortcut(.defaultAction)
                .buttonStyle(.borderedProminent)
                .disabled(!ready || work != nil)
        }
    }

    @ViewBuilder private func sameAccount(_ same: AppModel.SameAccount) -> some View {
        SheetTitle(provider: provider, text: "That is the same account")
        Group {
            if provider.usesPastedKey {
                Text("This key belongs to an account that is already here as \(same.existing).")
                Text("Paste a key from the other account.")
            } else {
                Text("You signed in to \(same.email ?? "that account") again, which is already here as \(same.existing).")
                Text("Sign out of \(provider.siteName) in your browser, or use a private window, then try again.")
            }
        }
        .fixedSize(horizontal: false, vertical: true)
        HStack {
            Spacer()
            Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
            Button("Try again") { self.same = nil; key = "" }
                .keyboardShortcut(.defaultAction)
                .buttonStyle(.borderedProminent)
        }
    }

    private func start() {
        guard ready, work == nil else { return }
        error = nil
        work = Task {
            do {
                try await model.addAccount(provider, name: name, key: provider.usesPastedKey ? key : nil,
                                           budgetDollars: Double(budget.replacingOccurrences(of: ",", with: ".")))
                dismiss()
            } catch let twin as AppModel.SameAccount {
                same = twin
            } catch is CancellationError {
            } catch {
                self.error = userMessage(error)
            }
            work = nil
        }
    }
}

/// Names or renames an account.
struct RenameSheet: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.dismiss) private var dismiss
    var id: AccountID
    @State var name: String

    private var problem: String? { model.nameProblem(name, for: id.provider, except: id) }
    private var isEmpty: Bool { cleanAccountName(name: name).isEmpty }

    var body: some View {
        VStack(alignment: .leading, spacing: 16) {
            SheetTitle(provider: id.provider, text: "Name this account")
            NameField(title: "Name", name: $name, problem: problem)
            if !id.isAdded {
                Text("Leave it empty to show just \(id.provider.displayName).").font(.caption).foregroundStyle(.secondary)
            }
            HStack {
                Spacer()
                Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
                Button("Save") { model.setName(id, name); dismiss() }
                    .keyboardShortcut(.defaultAction)
                    .buttonStyle(.borderedProminent)
                    .disabled(problem != nil || (isEmpty && id.isAdded))
            }
        }
        .padding(22)
        .frame(width: 380)
    }
}

/// Asks before an added account is taken out of Usaige.
struct RemoveAccountSheet: View {
    @EnvironmentObject private var model: AppModel
    @Environment(\.dismiss) private var dismiss
    var state: AppModel.ProviderState

    var body: some View {
        let provider = state.provider
        VStack(alignment: .leading, spacing: 14) {
            SheetTitle(provider: provider, text: "Disconnect \(state.title)?")
            Group {
                if let cli = provider.cliName {
                    Text("Usaige signs \(cli) out of \(state.name ?? "this account") and deletes the folder it made for it.")
                    Text("Your other accounts, and the one in your terminal, stay signed in.")
                } else if provider == .cursor {
                    Text("Usaige forgets its Cursor key for \(state.name ?? "this account"). Delete it in the Cursor dashboard to revoke it now.")
                } else {
                    Text("Usaige forgets the key for \(state.name ?? "this account"). It stays valid until you delete it at \(provider.displayName).")
                }
            }
            .fixedSize(horizontal: false, vertical: true)
            HStack {
                Spacer()
                Button("Cancel") { dismiss() }.keyboardShortcut(.cancelAction)
                Button("Disconnect") { dismiss(); model.removeAccount(state.id) }
                    .buttonStyle(.borderedProminent)
                    .tint(.red)
            }
        }
        .padding(22)
        .frame(width: 440)
    }
}

private struct SheetTitle: View {
    var provider: ProviderID
    var text: String

    var body: some View {
        HStack(spacing: 10) {
            ProviderIcon(provider: provider, size: 20)
                .foregroundStyle(provider.brandColor)
                .frame(width: 36, height: 36)
                .background(provider.brandColor.opacity(0.12), in: RoundedRectangle(cornerRadius: 8))
            Text(text).font(.title3.weight(.semibold))
        }
    }
}

/// An account name with the reason it can't be used under it.
private struct NameField: View {
    var title: String
    @Binding var name: String
    var problem: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            Text(title).fontWeight(.semibold)
            TextField("Work", text: $name)
                .textFieldStyle(.roundedBorder)
                .overlay(RoundedRectangle(cornerRadius: 5).strokeBorder(.red, lineWidth: problem == nil ? 0 : 1))
                .accessibilityLabel(title)
            if let problem {
                Text(problem).font(.caption).foregroundStyle(.red).fixedSize(horizontal: false, vertical: true)
            }
        }
    }
}

private extension ProviderID {
    /// The CLI that keeps the sign-in, for providers read through one.
    var cliName: String? {
        switch self {
        case .anthropic: "Claude Code"
        case .codex: "Codex"
        default: nil
        }
    }

    /// What the user is signed in to in the browser.
    var siteName: String { self == .codex ? "ChatGPT" : displayName }

    var addAccountIntro: String {
        if let cliName {
            return "\(cliName) signs in to it in a separate folder. The account in your terminal stays signed in."
        }
        switch self {
        case .cursor: return "Usaige gets its own key for this account too, shown in that account's Cursor dashboard."
        case .claudeAPI, .openaiAPI: return "Paste an Admin key from the other organization. Each account has its own budget and alerts."
        case .copilot: return "Paste a fine-grained token from the other GitHub account. Each account has its own allowance and alerts."
        default: return "Paste a key from the other account. Each account has its own alerts."
        }
    }
}
