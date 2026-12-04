import SpextCore
import SwiftUI

/// Settings › Continuations: the candidate bar's grey continuation while typing English and
/// after a dictation, from the user's own completion endpoint. Off until the user agrees that
/// the text before the cursor is sent there.
struct AutocompleteSettingsView: View {
    @State private var settings = SpextSettings().autocomplete
    @State private var asksConsent = false
    @State private var ownKey = KeychainSecretStore().read(KeychainSecretStore.autocompleteAccount) ?? ""
    @State private var checking = false
    private let llmConfigured = SpextSettings().llmConfigured

    var body: some View {
        Form {
            Section {
                Toggle("autocomplete.enabled", isOn: Binding(
                    get: { settings.consentedAt != nil },
                    set: { on in
                        if on { asksConsent = true } else { settings.consentedAt = nil }
                    }
                ))
                .accessibilityIdentifier("autocomplete.enabled")
            } footer: {
                Text("autocomplete.footer")
            }
            Section {
                TextField("autocomplete.baseURL", text: $settings.baseURL,
                          prompt: Text(llmConfigured ? "autocomplete.baseURL.same" : "autocomplete.baseURL.placeholder"))
                    .keyboardType(.URL).textInputAutocapitalization(.never).autocorrectionDisabled()
                TextField("autocomplete.model", text: $settings.model)
                    .textInputAutocapitalization(.never).autocorrectionDisabled()
                    .accessibilityIdentifier("autocomplete.model")
                Toggle("autocomplete.ownKey", isOn: $settings.ownKey)
                if settings.ownKey { SecureField("correction.apiKey", text: $ownKey) }
                Button(checking ? "autocomplete.checking" : "autocomplete.check", action: check)
                    .disabled(checking || settings.model.isEmpty)
                if let capability = settings.capability {
                    Text(LocalizedStringKey.dynamic("autocomplete.capability.\(capability.rawValue)"))
                        .font(.footnote)
                        .foregroundStyle(capability == .unsupported ? Color.orange : Color.secondary)
                }
            } header: {
                Text("autocomplete.endpoint")
            } footer: {
                Text("autocomplete.endpoint.footer")
            }
            Section {
                Stepper(value: $settings.pauseMs, in: 300...2000, step: 100) {
                    LabeledContent("autocomplete.pause", value: "\(settings.pauseMs) ms")
                }
                Stepper(value: $settings.perMinute, in: 1...60) {
                    LabeledContent("autocomplete.perMinute", value: "\(settings.perMinute)")
                }
                Stepper(value: $settings.perDay, in: 10...5000, step: 50) {
                    LabeledContent("autocomplete.perDay", value: "\(settings.perDay)")
                }
                LabeledContent("autocomplete.usedToday",
                               value: "\(AutocompleteRateLimiter.usedToday(UserDefaults(suiteName: SpextIdentifiers.appGroup)))")
            } header: {
                Text("autocomplete.limits")
            } footer: {
                Text("autocomplete.limits.footer")
            }
            Section("autocomplete.privacy") {
                Text("autocomplete.privacy.body").font(.footnote)
            }
        }
        .navigationTitle("settings.autocomplete")
        .alert("autocomplete.consent.title", isPresented: $asksConsent) {
            Button("autocomplete.consent.agree") { settings.consentedAt = Date() }
            Button("common.cancel", role: .cancel) {}
        } message: {
            Text("autocomplete.consent.body")
        }
        .onChange(of: settings) { _, value in SpextSettings().autocomplete = value }
        .onDisappear {
            try? KeychainSecretStore().write(settings.ownKey ? ownKey : nil, for: KeychainSecretStore.autocompleteAccount)
        }
    }

    private func check() {
        try? KeychainSecretStore().write(settings.ownKey ? ownKey : nil, for: KeychainSecretStore.autocompleteAccount)
        let endpoint = settings.endpoint(settings: SpextSettings(), secrets: KeychainSecretStore())
        checking = true
        Task {
            let capability = await CompletionClient(http: URLSessionHTTPClient()).probe(endpoint)
            settings.capability = capability
            checking = false
        }
    }
}
