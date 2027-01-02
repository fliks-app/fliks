import AVKit
import SwiftUI

/// A live channel in the system player: the remote's channel gestures zap, the info panel lists channels.
struct LivePlayerView: View {
    let channelId: Int
    var onExit: () -> Void

    @State private var coordinator = PlayerCoordinator()
    @State private var zapper = LiveZapper()
    @State private var errorText: String?
    @State private var backgrounded = false
    @Environment(\.scenePhase) private var scenePhase
    private let store = LiveTvStore.shared

    private var failure: String? {
        errorText ?? coordinator.liveRefusal ?? coordinator.limitCode.map { tr("errors.\($0)") }
            ?? (coordinator.fatalError ? tr("liveTv.error_play_failed") : nil)
    }

    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()
            // The system player keeps the focus: it leaves the screen for the error's buttons to take it.
            if let player = coordinator.player, failure == nil {
                PlayerContainer(player: player, coordinator: coordinator) { vc in
                    vc.delegate = zapper
                    zapper.showChannels(in: vc)
                }
                .ignoresSafeArea()
            }
            if coordinator.recoveringHint {
                Text(tr("player.reconnecting"))
                    .font(.callout)
                    .padding(12)
                    .background(.black.opacity(0.6), in: RoundedRectangle(cornerRadius: 8))
                    .padding(.top, 60)
                    .frame(maxHeight: .infinity, alignment: .top)
            }
            if let text = failure {
                VStack(spacing: 24) {
                    Image(systemName: "exclamationmark.triangle.fill").font(.system(size: 64))
                    Text(text).font(.title2).multilineTextAlignment(.center)
                    HStack(spacing: 30) {
                        Button(tr("common.retry")) { Task { await zapper.tune(zapper.channelId) } }
                        Button(tr("liveTv.player.channel_down")) { Task { await zapper.step(-1) } }
                        Button(tr("liveTv.player.channel_up")) { Task { await zapper.step(1) } }
                        Button(tr("common.back"), action: onExit)
                    }
                }
                .padding(60)
            } else if coordinator.player == nil {
                ProgressView().controlSize(.large).tint(.white)
            }
        }
        .task {
            zapper.channelId = channelId
            zapper.attach(coordinator) { errorText = $0 }
            store.onSessionTaken = { sid in
                guard sid == coordinator.playback.sessionId else { return }
                zapper.taken = true
                coordinator.releaseLive()
                errorText = tr("liveTv.recordings.taken")
            }
            await zapper.start()
        }
        // The programme on air changes under the same channel; ask again while the guide has none current.
        .task(id: zapper.program?.endsAt) {
            while !Task.isCancelled {
                try? await Task.sleep(for: .seconds(max(30, zapper.program?.endsAt.timeIntervalSinceNow ?? 0)))
                if !Task.isCancelled { await zapper.loadProgram() }
            }
        }
        .onChange(of: store.recordings) { _, _ in zapper.refreshActions() }
        .onChange(of: scenePhase) { _, phase in
            // A hidden app holds no tuner.
            if phase == .background {
                backgrounded = true
                coordinator.releaseLive()
            } else if phase == .active, backgrounded {
                backgrounded = false
                if !zapper.taken { Task { await zapper.tune(zapper.channelId) } }
            }
        }
        .onDisappear {
            store.onSessionTaken = nil
            coordinator.teardown()
        }
    }
}

/// The channel on screen and the moves between channels.
@MainActor @Observable
final class LiveZapper: NSObject, @preconcurrency AVPlayerViewControllerDelegate {
    var channelId = 0
    private(set) var channels: [LiveChannel] = []
    private(set) var program: LiveProgram?
    /// A lost tuner is not retaken by itself.
    @ObservationIgnored var taken = false

    @ObservationIgnored private weak var coordinator: PlayerCoordinator?
    @ObservationIgnored private var report: (String?) -> Void = { _ in }
    @ObservationIgnored private var turn = 0

    var channel: LiveChannel? { channels.first { $0.id == channelId } }

    func attach(_ coordinator: PlayerCoordinator, report: @escaping (String?) -> Void) {
        self.coordinator = coordinator
        self.report = report
    }

    func start() async {
        async let lineup = LiveTvAPI.channels()
        await tune(channelId)
        channels = (try? await lineup) ?? []
        refreshActions()
        await LiveTvStore.shared.loadRecordings()
        await loadProgram()
    }

    /// False when the channel did not open, or a later zap took over.
    @discardableResult
    func tune(_ id: Int) async -> Bool {
        turn += 1
        let mine = turn
        channelId = id
        program = nil
        report(nil)
        refreshActions()
        do {
            try await coordinator?.tune(channelId: id)
        } catch {
            guard mine == turn, !(error is CancellationError) else { return false }
            coordinator?.releaseLive()
            report(LiveTvRefusal.playMessage(error))
            return false
        }
        guard mine == turn else { return false }
        taken = false
        Task { await loadProgram() }
        return true
    }

    /// The next or previous channel of the lineup, which wraps.
    @discardableResult
    func step(_ offset: Int) async -> Bool {
        guard let index = channels.firstIndex(where: { $0.id == channelId }) else { return false }
        return await tune(channels[Self.wrap(index + offset, channels.count)].id)
    }

    nonisolated static func wrap(_ index: Int, _ count: Int) -> Int { ((index % count) + count) % count }

    func loadProgram() async {
        guard let channel else { return }
        let found = try? await LiveTvAPI.onNow(channel)
        guard channel.id == channelId else { return }
        program = found?.now
        coordinator?.applyLiveMetadata(title: program?.title ?? channel.name, channel: channel.name,
                                       overview: program?.description)
        refreshActions()
    }

    /// The transport bar's channel buttons, and the record ones for the programme on air.
    func refreshActions() {
        coordinator?.liveActions = channelActions + recordActions
    }

    /// For the remotes whose gestures the system never turns into a channel skip.
    private var channelActions: [UIMenuElement] {
        guard channels.count > 1 else { return [] }
        return [(-1, "liveTv.player.channel_down", "chevron.down"), (1, "liveTv.player.channel_up", "chevron.up")]
            .map { offset, key, symbol in
                UIAction(title: tr(key), image: UIImage(systemName: symbol)) { [weak self] _ in
                    Task { @MainActor in await self?.step(offset) }
                }
            }
    }

    private var recordActions: [UIMenuElement] {
        let store = LiveTvStore.shared
        guard store.canRecord, let channel, let program else { return [] }
        let offer = store.offer(channel, startsAt: program.startsAt)
        var actions: [UIMenuElement] = [
            UIAction(title: tr(offer.labelKey), image: UIImage(systemName: offer == .record ? "record.circle" : "record.circle.fill"),
                     attributes: offer.enabled ? [] : .disabled) { _ in
                Task { @MainActor in
                    if case .cancel(let recording) = offer {
                        _ = await store.cancel(recording)
                    } else {
                        await store.record(channel.id, startsAt: program.startsAt)
                    }
                }
            }
        ]
        let rule = store.rule(channel: channel.id, title: program.title)
        if rule != nil || store.libraryState(channel) == "ok" {
            let key = rule == nil ? "liveTv.recordings.record_series" : "liveTv.recordings.cancel_series"
            actions.append(UIAction(title: tr(key), image: UIImage(systemName: "repeat.circle")) { _ in
                Task { @MainActor in
                    if let rule {
                        _ = await store.deleteRule(rule)
                    } else {
                        await store.recordSeries(channel.id, startsAt: program.startsAt)
                    }
                }
            })
        }
        return actions
    }

    func showChannels(in vc: AVPlayerViewController) {
        let panel = UIHostingController(rootView: LiveChannelPanel(zapper: self))
        panel.title = tr("liveTv.player.channels")
        panel.preferredContentSize = CGSize(width: 0, height: 420)
        vc.customInfoViewControllers = [panel]
    }

    func playerViewController(_ playerViewController: AVPlayerViewController,
                              skipToNextChannel completion: @escaping (Bool) -> Void) {
        Task { completion(await step(1)) }
    }

    func playerViewController(_ playerViewController: AVPlayerViewController,
                              skipToPreviousChannel completion: @escaping (Bool) -> Void) {
        Task { completion(await step(-1)) }
    }
}

private struct LiveChannelPanel: View {
    let zapper: LiveZapper
    /// The lineup from the channel on air when the panel opened: a scroll from code drags the system panel with it.
    @State private var listed: [LiveChannel] = []

    var body: some View {
        ScrollView {
            LazyVStack(spacing: 10) {
                ForEach(listed) { channel in
                    Button {
                        Task { await zapper.tune(channel.id) }
                    } label: {
                        HStack(spacing: 20) {
                            LiveLogo(channel: channel).frame(width: 90, height: 50)
                            Text([channel.number.map(String.init), channel.name].compactMap { $0 }.joined(separator: " "))
                            Spacer()
                            if channel.id == zapper.channelId { Image(systemName: "checkmark") }
                        }
                    }
                }
            }
            .padding(.horizontal, 80)
            .padding(.vertical, 20)
        }
        .onAppear {
            let start = zapper.channels.firstIndex { $0.id == zapper.channelId } ?? 0
            listed = Array(zapper.channels[start...] + zapper.channels[..<start])
        }
    }
}
