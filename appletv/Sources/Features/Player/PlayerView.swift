import SwiftUI
import UIKit
import Foundation
import AVFoundation
import AVKit

/// Fullscreen tvOS player: a wrapped `AVPlayerViewController` (system scrub bar and pickers),
/// with next-episode surfaced as `contextualActions`.
struct PlayerView: View {
    let mediaFileId: Int
    let mediaId: Int
    let episodeId: Int?
    let startAt: Double?
    var startPaused = false
    var launch: LaunchTracks?
    /// From the player this one replaces.
    var handover: PlaybackHandover?
    /// Called when the user dismisses a terminal error card.
    var onExit: () -> Void

    @State private var coordinator = PlayerCoordinator()
    @State private var partyController: PartyController?
    @State private var partyBound = false
    @Environment(PartyService.self) private var party
    @State private var loading = true
    @State private var loadErrorText: String?
    @State private var capacity: PlaybackCapacity?

    var body: some View {
        ZStack {
            Color.black.ignoresSafeArea()

            if let player = coordinator.player {
                PlayerContainer(player: player, coordinator: coordinator)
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

            if coordinator.showSkipCommercial {
                SkipIntroButton(progress: coordinator.skipCommercialProgress,
                                secondsLeft: coordinator.skipCommercialSecondsLeft,
                                label: "player.edl.skip_commercial", onDismiss: { coordinator.dismissSkipCue() }) {
                    coordinator.skipCommercial()
                }
                    .id(coordinator.skipCommercialOrdinal)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomTrailing)
                    .padding(60)
            } else if coordinator.showSkipIntro {
                SkipIntroButton(progress: coordinator.skipIntroProgress,
                                secondsLeft: coordinator.skipIntroSecondsLeft,
                                onDismiss: { coordinator.dismissSkipCue() }) { coordinator.skipIntro() }
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomTrailing)
                    .padding(60)
            }

            if partyController != nil {
                PartyReactionsOverlay()
                PartyBubbles()
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .bottomLeading)
                    .padding(60)
            }

            if let notice = coordinator.edlNotice {
                Text(notice)
                    .font(.callout)
                    .padding(12)
                    .background(.black.opacity(0.6), in: RoundedRectangle(cornerRadius: 8))
                    .padding(.top, 60)
                    .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topTrailing)
                    .padding(.trailing, 60)
            }

            if let capacity {
                CapacityCard(capacity: capacity, onStop: { device in await stop(device) }, onBack: onExit)
            } else if let text = loadErrorText ?? coordinator.limitCode.map({ tr("errors.\($0)") })
                ?? (coordinator.fatalError ? tr("player.playback_error") : nil) {
                VStack(spacing: 20) {
                    Image(systemName: "exclamationmark.triangle.fill").font(.system(size: 64))
                    Text(text).font(.title2)
                    Button(tr("common.ok"), action: onExit)
                }
                .foregroundStyle(.white)
            } else if loading {
                ProgressView().controlSize(.large).tint(.white)
            }
        }
        .task { await run() }
        .onChange(of: coordinator.showSkipIntro || coordinator.showSkipCommercial) { _, showing in
            // The cue held the focus: give it back to the player's own controls.
            guard !showing else { return }
            coordinator.playerViewController?.setNeedsFocusUpdate()
            coordinator.playerViewController?.updateFocusIfNeeded()
        }
        .confirmationDialog(tr("party.tv_leave"), isPresented: Binding(get: { party.leaveConfirm }, set: { party.leaveConfirm = $0 }),
                            titleVisibility: .visible) {
            Button(tr("party.tv_leave_host_confirm"), role: .destructive) { Task { await party.endParty() } }
            Button(tr("common.cancel"), role: .cancel) {}
        } message: { Text(trp("party.tv_leave_host_message", ["name": party.party?.name ?? ""])) }
        .onDisappear {
            if let partyController { partyController.detach() } else if partyBound { Task { await party.leave() } }
            party.onClosed = nil
            NotificationToastService.shared.onStreamReload = nil
            coordinator.teardown()
        }
    }

    private func run() async {
        coordinator.onStopRequested = onExit
        // Set here, not on appear: the player a remote load replaces clears it on its way out.
        NotificationToastService.shared.onStreamReload = { coordinator.reloadStream(sessionId: $0) }
        let inParty = party.takeHandoff()
        partyBound = inParty
        do {
            try await coordinator.load(mediaFileId: mediaFileId, mediaId: mediaId, episodeId: episodeId,
                                       startAt: startAt, autoplay: !inParty && !startPaused,
                                       prerollPaused: startPaused && !inParty, launch: inParty ? nil : launch,
                                       handover: inParty ? nil : handover)
            if inParty {
                party.onClosed = { _ in onExit() }
                let controller = PartyController(player: coordinator)
                partyController = controller
                controller.attach()
            }
        } catch APIError.capacity(let refused) {
            capacity = refused
            if inParty { await party.leave() }
        } catch APIError.refused(let code) {
            loadErrorText = tr("errors.\(code)")
            if inParty { await party.leave() }
        } catch {
            loadErrorText = tr("player.load_error")
            if inParty { await party.leave() }
        }
        loading = false
    }

    /// Ends every session of the device, then relaunches the playback it was blocking.
    private func stop(_ device: PlaybackCapacity.Device) async {
        for sid in device.allSids { try? await APIClient.shared.delete("/api/stream/sessions/\(sid)") }
        capacity = nil
        loading = true
        await run()
    }
}

/// Bridges the coordinator's `AVPlayer` into a native `AVPlayerViewController`.
struct PlayerContainer: UIViewControllerRepresentable {
    let player: AVPlayer
    let coordinator: PlayerCoordinator
    var configure: ((AVPlayerViewController) -> Void)?

    func makeUIViewController(context: Context) -> AVPlayerViewController {
        let vc = AVPlayerViewController()
        vc.player = player
        vc.requiresLinearPlayback = coordinator.initialSeekPending
        vc.view.addGestureRecognizer(coordinator.placingPlayPause)
        coordinator.playerViewController = vc
        coordinator.applyTransportMenus()
        configure?(vc)
        return vc
    }

    func updateUIViewController(_ uiViewController: AVPlayerViewController, context: Context) {
        if uiViewController.player !== player {
            uiViewController.player = player
        }
    }
}

/// Skip-intro badge whose fill empties over the reveal window; custom focus ring, focused on appear.
private struct SkipIntroButton: View {
    let progress: Double      // 0..1 elapsed
    let secondsLeft: Int
    var label = "player.skip_intro"
    var onDismiss: () -> Void
    var action: () -> Void
    @FocusState private var focused: Bool

    var body: some View {
        Button(action: action) {
            HStack(spacing: 10) {
                Image(systemName: "forward.end.fill")
                Text("\(tr(label)) (\(secondsLeft))")
            }
            .font(.callout.weight(.semibold))
            .foregroundStyle(.white)
            .padding(.horizontal, 22)
            .padding(.vertical, 12)
            .background(alignment: .leading) {
                GeometryReader { geo in
                    Rectangle()
                        .fill(.white.opacity(0.28))
                        .frame(width: geo.size.width * (1 - min(1, max(0, progress))))
                        .animation(.linear(duration: 1), value: progress)
                }
            }
            .background(.white.opacity(0.14))
            .clipShape(Capsule())
            .overlay(Capsule().strokeBorder(.white, lineWidth: focused ? 4 : 0))
        }
        .buttonStyle(SkipCueStyle())
        .scaleEffect(focused ? 1.06 : 1)
        .focused($focused)
        .onAppear { focused = true }
        .onExitCommand(perform: onDismiss)
        .animation(.easeOut(duration: 0.15), value: focused)
    }
}

private struct SkipCueStyle: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label.opacity(configuration.isPressed ? 0.85 : 1)
    }
}


/// The account's playback limit refused this open: the devices holding a slot, each stoppable.
private struct CapacityCard: View {
    let capacity: PlaybackCapacity
    var onStop: (PlaybackCapacity.Device) async -> Void
    var onBack: () -> Void
    @State private var busy = false
    @FocusState private var focus: String?

    private var title: String {
        capacity.kind == .stream
            ? trp("player.capacity_title_stream", ["limit": String(capacity.limit)])
            : tr("player.capacity_title_transcode")
    }

    private var message: String {
        trp(capacity.kind == .stream ? "errors.stream_user_at_capacity" : "errors.transcode_user_at_capacity",
            ["limit": String(capacity.limit)])
    }

    private func since(_ ms: Double?) -> String? {
        guard let ms else { return nil }
        let time = Date(timeIntervalSince1970: ms / 1000).formatted(date: .omitted, time: .shortened)
        return trp("player.capacity_since", ["time": time])
    }

    var body: some View {
        VStack(alignment: .leading, spacing: 28) {
            Label(title, systemImage: "play.rectangle.on.rectangle").font(.title2.weight(.semibold))
            Text(message).font(.body).foregroundStyle(.secondary)
            ForEach(capacity.sessions) { device in
                HStack(spacing: 24) {
                    VStack(alignment: .leading, spacing: 4) {
                        Text(device.device.isEmpty ? tr("player.capacity_other_device") : device.device).font(.headline)
                        let detail = [device.title, since(device.startedAt)].compactMap { $0 }.joined(separator: " · ")
                        if !detail.isEmpty { Text(detail).font(.callout).foregroundStyle(.secondary) }
                    }
                    Spacer(minLength: 24)
                    Button(tr("player.capacity_stop")) {
                        busy = true
                        Task { await onStop(device); busy = false }
                    }
                    .disabled(busy)
                    .focused($focus, equals: device.sid)
                }
            }
            Button(tr("common.back"), action: onBack).disabled(busy)
                .focused($focus, equals: "back")
        }
        .padding(48)
        .frame(maxWidth: 900)
        .background(.regularMaterial, in: RoundedRectangle(cornerRadius: 24))
        .onAppear { focus = capacity.sessions.first?.sid ?? "back" }
    }
}