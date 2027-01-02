import SwiftUI

/// Now Playing of an audiobook or an episode: chapters, jumps, speed and the sleep timer.
struct SpokenPlayerView: View {
    let track: QueueTrack
    var onOpenPage: () -> Void

    @State private var player = MusicPlayer.shared
    @FocusState private var focus: Control?
    @Environment(Backdrop.self) private var backdrop

    private enum Control: Hashable { case play, seek }

    private var chapterIndex: Int? { player.chapters.lastIndex { $0.startSeconds <= player.position } }

    var body: some View {
        VStack(spacing: 0) {
            Text(track.albumTitle).font(.headline).lineLimit(1).padding(.bottom, 24)
            HStack(alignment: .top, spacing: 72) {
                trackColumn
                if !player.chapters.isEmpty { chapterList }
            }
            Spacer(minLength: 16)
            seekBar
            transport.padding(.top, 10)
        }
        .padding(.horizontal, 77)
        .padding(.vertical, 20)
        .frame(maxWidth: .infinity, maxHeight: .infinity)
        .ignoresSafeArea(edges: .horizontal)
        .defaultFocus($focus, .play)
        .onAppear { backdrop.url = track.coverUrl }
        .onChange(of: track.uid) { _, _ in backdrop.url = track.coverUrl }
    }

    private var trackColumn: some View {
        VStack(alignment: .leading, spacing: 18) {
            PosterImage(path: track.coverUrl, size: .full)
                .frame(width: 520, height: 520)
                .clipShape(RoundedRectangle(cornerRadius: 16))
            VStack(alignment: .leading, spacing: 4) {
                Text(track.title).font(.system(size: 34, weight: .semibold)).lineLimit(1)
                Text(chapterIndex.map { player.chapters[$0].name($0) } ?? track.artists)
                    .font(.system(size: 28)).foregroundStyle(.secondary).lineLimit(1)
            }
        }
        .frame(width: 520)
    }

    private var chapterList: some View {
        ScrollViewReader { proxy in
            ScrollView {
                LazyVStack(spacing: 10) {
                    ForEach(Array(player.chapters.enumerated()), id: \.offset) { i, c in
                        TrackLine(number: String(i + 1), title: c.name(i),
                                  duration: MusicFormat.duration(c.endSeconds - c.startSeconds), playing: i == chapterIndex) {
                            player.perform(.seek(c.startSeconds))
                        }
                        .id(i)
                    }
                }
                .padding(.vertical, 8)
                .padding(.horizontal, 24)
            }
            .onAppear { if let i = chapterIndex { proxy.scrollTo(i, anchor: .top) } }
        }
        .frame(maxWidth: .infinity, maxHeight: 560)
        .focusSection()
    }

    /// Left and right jump like the buttons.
    private var seekBar: some View {
        VStack(spacing: 10) {
            GeometryReader { geo in
                ZStack(alignment: .leading) {
                    Capsule().fill(.white.opacity(0.2))
                    Capsule().fill(.white)
                        .frame(width: geo.size.width * (player.duration > 0 ? min(player.position / player.duration, 1) : 0))
                }
            }
            .frame(height: focus == .seek ? 16 : 8)
            HStack {
                Text(MusicFormat.duration(player.position))
                Spacer()
                Text(status)
                Spacer()
                Text("-" + MusicFormat.duration(max(player.duration - player.position, 0)))
            }
            .font(.callout.monospacedDigit()).foregroundStyle(.secondary)
        }
        .focusable()
        .focused($focus, equals: .seek)
        .onMoveCommand { direction in
            switch direction {
            case .left: jump(-player.skipBack)
            case .right: jump(player.skipForward)
            default: break
            }
        }
        .animation(.easeOut(duration: 0.12), value: focus)
    }

    /// The speed, and the sleep timer while one runs.
    private var status: String {
        let sleep: String? = switch player.sleep {
        case .minutes(let n): tr("media_detail.runtime_minutes", n)
        case .chapter: tr("audio_player.sleep_chapter")
        case nil: nil
        }
        return [speedLabel(player.speed), sleep.map { tr("audio_player.sleep") + " " + $0 }]
            .compactMap { $0 }.joined(separator: " · ")
    }

    private var transport: some View {
        ZStack {
            HStack(spacing: 40) {
                if !player.chapters.isEmpty {
                    RoundButton(symbol: "backward.end.fill", size: 80, label: tr("audio_player.previous_chapter")) {
                        player.perform(.previous)
                    }
                }
                RoundButton(symbol: "gobackward.\(player.skipBack)", size: 80,
                            label: trp("audio_player.skip_back", ["s": String(player.skipBack)])) { jump(-player.skipBack) }
                RoundButton(symbol: player.isPlaying ? "pause.fill" : "play.fill", size: 112, filled: true,
                            label: tr(player.isPlaying ? "audio_player.pause" : "audio_player.play")) {
                    player.togglePlayPause()
                }
                .focused($focus, equals: .play)
                RoundButton(symbol: "goforward.\(player.skipForward)", size: 80,
                            label: trp("audio_player.skip_forward", ["s": String(player.skipForward)])) { jump(player.skipForward) }
                if !player.chapters.isEmpty {
                    RoundButton(symbol: "forward.end.fill", size: 80, label: tr("audio_player.next_chapter")) {
                        player.perform(.next)
                    }
                }
            }
            HStack(spacing: 20) {
                Spacer()
                speedMenu
                sleepMenu
                moreMenu
            }
        }
        .focusSection()
    }

    private var speedMenu: some View {
        RoundMenu(symbol: "gauge.with.needle", size: 72, label: tr("audio_player.speed")) {
            ForEach(SpokenPrefs.speeds, id: \.self) { s in
                check(speedLabel(s), player.speed == s) { player.speed = s }
            }
        }
    }

    private var sleepMenu: some View {
        RoundMenu(symbol: "moon.zzz", size: 72, label: tr("audio_player.sleep")) {
            check(tr("music_player.crossfade_off"), player.sleep == nil) { player.setSleep(nil) }
            ForEach(SpokenPrefs.sleepMinutes, id: \.self) { n in
                check(tr("media_detail.runtime_minutes", n), player.sleep == .minutes(n)) { player.setSleep(.minutes(n)) }
            }
            if !player.chapters.isEmpty {
                Button(tr("audio_player.sleep_chapter")) { player.sleepAtChapterEnd() }
            }
        }
    }

    private var moreMenu: some View {
        RoundMenu(symbol: "ellipsis", size: 72, label: tr("common.more")) {
            Button(action: onOpenPage) { Label(track.albumTitle, systemImage: "info.circle") }
            Menu(trp("audio_player.skip_back", ["s": String(player.skipBack)])) {
                ForEach(SpokenPrefs.skips, id: \.self) { n in
                    check(trp("audio_player.skip_back", ["s": String(n)]), player.skipBack == n) { player.skipBack = n }
                }
            }
            Menu(trp("audio_player.skip_forward", ["s": String(player.skipForward)])) {
                ForEach(SpokenPrefs.skips, id: \.self) { n in
                    check(trp("audio_player.skip_forward", ["s": String(n)]), player.skipForward == n) { player.skipForward = n }
                }
            }
        }
    }

    /// A menu row with the system's check.
    private func check(_ title: String, _ on: Bool, _ pick: @escaping () -> Void) -> some View {
        Toggle(title, isOn: Binding(get: { on }, set: { if $0 { pick() } }))
    }

    private func speedLabel(_ s: Double) -> String { String(format: "%g×", s) }

    private func jump(_ seconds: Int) { player.perform(.seek(player.position + Double(seconds))) }
}
