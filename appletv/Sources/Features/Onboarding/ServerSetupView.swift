import SwiftUI

/// First-run / "change server" screen. Connect probes the typed URL directly
/// (not yet saved, so not through `APIClient`) and only saves a server that answers.
struct ServerSetupView: View {
    @Environment(ServerStore.self) private var server
    @Environment(AuthService.self) private var auth

    @State private var url: String
    @State private var connectTask: Task<Void, Never>?
    @State private var failed = false

    init() {
        let current = ServerStore.shared.url
        _url = State(initialValue: current.isEmpty ? "http://" : current)
    }

    var body: some View {
        VStack(spacing: 28) {
            Image("FliksLogo")
                .resizable()
                .scaledToFit()
                .frame(height: 120)
                .padding(.bottom, 12)

            Text(tr("setup.title")).font(.system(size: 44, weight: .bold))

            TextField(tr("setup.url_placeholder"), text: $url)
                .autocorrectionDisabled()
                .keyboardType(.URL)
                .frame(maxWidth: 700)
                .onSubmit(connect)
                .onChange(of: url) { _, _ in
                    connectTask?.cancel()
                    connectTask = nil
                    failed = false
                }

            // Stays enabled while busy: disabling the focused button would throw focus elsewhere.
            Button(action: connect) {
                HStack(spacing: 16) {
                    if connectTask != nil { ProgressView() }
                    Text(tr("setup.connect"))
                }
                .frame(minWidth: 400)
            }
            .buttonStyle(.borderedProminent)

            Text(tr("setup.test_error"))
                .foregroundStyle(.red)
                .opacity(failed ? 1 : 0)

            if !server.knownServers.isEmpty {
                VStack(alignment: .leading, spacing: 12) {
                    Text(tr("setup.known_servers"))
                        .font(.headline)
                        .foregroundStyle(.secondary)
                    ForEach(server.knownServers) { known in
                        Button {
                            useKnown(known)
                        } label: {
                            HStack {
                                Text(known.name ?? known.url)
                                Spacer()
                                if let user = known.lastUsername {
                                    Text(user).foregroundStyle(.secondary)
                                }
                            }
                        }
                    }
                }
                .frame(maxWidth: 700)
            }
        }
        .padding(60)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .background(
            RadialGradient(colors: [Color.fliks("primary").opacity(0.35), .black],
                           center: .top, startRadius: 0, endRadius: 1400)
                .ignoresSafeArea()
        )
        // The logo's wordmark is white: this screen stays dark whatever the system appearance.
        .environment(\.colorScheme, .dark)
    }

    private func connect() {
        let base = trimSlashes(url)
        guard connectTask == nil, URL(string: base)?.host?.isEmpty == false else { return }
        failed = false
        connectTask = Task {
            let ok = await reachable(base)
            guard !Task.isCancelled else { return }
            connectTask = nil
            if ok {
                server.save(base)
                auth.resetForServerSwitch()
            } else {
                failed = true
            }
        }
    }

    /// 401 counts as reachable: the server answered, we're just not signed in.
    private func reachable(_ base: String) async -> Bool {
        guard let u = URL(string: base + "/api/auth/me") else { return false }
        do {
            let (_, response) = try await URLSession.shared.data(for: URLRequest(url: u, timeoutInterval: 10))
            let status = (response as? HTTPURLResponse)?.statusCode ?? 0
            return status == 401 || (200..<300).contains(status)
        } catch {
            return false
        }
    }

    /// One-tap "use this server": already known, no probe.
    private func useKnown(_ known: KnownServer) {
        server.save(known.url)
        auth.resetForServerSwitch()
    }

    private func trimSlashes(_ s: String) -> String {
        var s = s.trimmingCharacters(in: .whitespaces)
        while s.hasSuffix("/") { s.removeLast() }
        return s
    }
}
