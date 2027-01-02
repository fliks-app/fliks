import SwiftUI

/// What the live TV page opens over itself.
enum LiveSheet: Identifiable {
    case airing(LiveChannel, LiveProgram)
    case recording(Recording)
    case rule(RecordingRule)

    var id: String {
        switch self {
        case .airing(let channel, let program): "airing-\(channel.id)-\(program.id)"
        case .recording(let recording): "recording-\(recording.id)"
        case .rule(let rule): "rule-\(rule.id)"
        }
    }
}

/// Live TV: what is on now, the guide and the recordings.
struct LiveTvView: View {
    var onWatch: (_ channelId: Int) -> Void
    var onPlay: (_ mediaFileId: Int, _ mediaId: Int, _ episodeId: Int?) -> Void
    var onOpen: (_ mediaId: Int) -> Void

    private enum Tab: String, CaseIterable {
        case onNow = "liveTv.tab_on_now"
        case guide = "liveTv.tab_guide"
        case recordings = "liveTv.tab_recordings"
    }

    @State private var tab = Tab.onNow
    @State private var sheet: LiveSheet?
    /// Watched once the sheet is gone: a push under a cover is lost.
    @State private var watching: Int?
    /// Kept here so a tab keeps its place.
    @State private var guide = GuideModel()
    private let store = LiveTvStore.shared

    var body: some View {
        VStack(alignment: .leading, spacing: 24) {
            HStack(spacing: 20) {
                ForEach(Tab.allCases.filter { $0 != .recordings || store.canRecord }, id: \.self) { entry in
                    Button(tr(entry.rawValue)) { tab = entry }
                        .selectableButtonStyle(tab == entry)
                }
                Spacer()
            }
            .focusSection()
            switch tab {
            case .onNow: LiveOnNowView(onWatch: onWatch, onDetails: { sheet = .airing($0, $1) })
            case .guide: LiveGuideView(model: guide, onSelect: { sheet = .airing($0, $1) }, onWatch: onWatch)
            case .recordings: LiveRecordingsView(onPlay: onPlay, onOpen: onOpen, onEdit: { sheet = $0 })
            }
        }
        .padding(.horizontal, 60)
        .padding(.top, 40)
        .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
        .task {
            await store.refresh()
            await store.loadRecordings()
        }
        .fullScreenCover(item: $sheet, onDismiss: {
            if let watching { onWatch(watching) }
            watching = nil
        }) { shown in
            switch shown {
            case .airing(let channel, let program):
                LiveProgramSheet(channel: channel, program: program) {
                    watching = channel.id
                    sheet = nil
                }
            case .recording(let recording): LivePaddingSheet(recording: recording)
            case .rule(let rule): LiveRuleSheet(rule: rule)
            }
        }
    }
}

enum LiveText {
    static func time(_ date: Date) -> String { format(date, "jm") }
    static func day(_ date: Date) -> String { format(date, "EEEdMMM") }

    private static func format(_ date: Date, _ template: String) -> String {
        let formatter = DateFormatter()
        formatter.locale = Locale(identifier: LocaleStore.shared.lang)
        formatter.setLocalizedDateFormatFromTemplate(template)
        return formatter.string(from: date)
    }

    static func span(_ start: Date, _ end: Date) -> String { "\(time(start)) – \(time(end))" }

    static func episode(season: Int?, episode: Int?, title: String?) -> String? {
        var parts: [String] = []
        if let season { parts.append("S\(season)") }
        if let episode { parts.append("E\(episode)") }
        let numbers = parts.joined(separator: " ")
        let label = [numbers, title ?? ""].filter { !$0.isEmpty }.joined(separator: " · ")
        return label.isEmpty ? nil : label
    }
}

/// A channel's logo, which only an authenticated request reads; its initials otherwise.
struct LiveLogo: View {
    let channel: LiveChannel
    @State private var image: UIImage?

    private var key: NSURL? {
        channel.logoPath == nil ? nil : NSURL(string: "livelogo:\(ServerStore.shared.resolveUrl(""))\(channel.id)")
    }

    var body: some View {
        ZStack {
            if let image {
                Image(uiImage: image).resizable().scaledToFit()
            } else {
                Text(String(channel.name.prefix(2)).uppercased()).font(.headline).foregroundStyle(.secondary)
            }
        }
        .task(id: channel.id) {
            image = key.flatMap { ImageCache.memory.object(forKey: $0) }
            guard image == nil, let key, let data = try? await LiveTvAPI.logo(channel.id),
                  let loaded = UIImage(data: data) else { return }
            ImageCache.memory.setObject(loaded, forKey: key, cost: data.count)
            image = loaded
        }
    }
}
