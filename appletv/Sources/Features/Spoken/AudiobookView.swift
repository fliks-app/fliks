import SwiftUI

/// An audiobook: listen or go on, its chapters and its audio editions.
struct AudiobookView: View {
    let mediaId: Int
    var onPlaying: () -> Void

    @State private var media: SpokenMedia?
    @State private var failed = false
    @State private var picked: Int?
    @State private var chapters: [Chapter] = []
    @Environment(Backdrop.self) private var backdrop

    private let player = MusicPlayer.shared

    var body: some View {
        Group {
            if let media, let book = media.book {
                content(media, book)
            } else if failed {
                SpokenFailure { await load() }
            } else {
                ProgressView().controlSize(.large).frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .task { await load() }
    }

    private func edition(_ book: BookDetail) -> BookEdition? {
        book.audioEditions.first { $0.id == picked } ?? book.listenEdition
    }

    private func content(_ media: SpokenMedia, _ book: BookDetail) -> some View {
        let edition = edition(book)
        let progress = book.progress.flatMap { $0.editionId == edition?.id && $0.progression > 0 && $0.progression < 1 ? $0.progression : nil }
        return ScrollView {
            VStack(alignment: .leading, spacing: 36) {
                SpokenHeader(cover: edition?.coverUrl ?? media.posterUrl, title: media.title,
                             facts: facts(book, edition, progress), overview: media.overview) {
                    // A book with no audio offers nothing to play.
                    if let edition {
                        Button { play(media, edition) } label: {
                            Label(tr(progress == nil ? "books_work.listen" : "books_work.continue_listening"), systemImage: "headphones")
                        }
                        .buttonStyle(.borderedProminent)
                    }
                }
                if book.audioEditions.count > 1 { editions(book, edition) }
                if let edition, !chapters.isEmpty { chapterList(media, edition) }
            }
            .padding(.horizontal, 60)
            .padding(.vertical, 48)
        }
        .onAppear { backdrop.url = media.fanartUrl ?? media.posterUrl }
        .task(id: edition?.id) {
            chapters = []
            if let id = edition?.id { chapters = await SpokenLoader.chapters(mediaId: mediaId, editionId: id) }
        }
    }

    private func editions(_ book: BookDetail, _ selected: BookEdition?) -> some View {
        VStack(alignment: .leading, spacing: 10) {
            Text(tr("books_work.editions")).font(.title3.bold())
            ForEach(book.audioEditions) { e in
                TrackLine(number: e.id == selected?.id ? "✓" : nil, title: e.name,
                          duration: MusicFormat.duration(e.durationSeconds)) { picked = e.id }
            }
        }
        .focusSection()
    }

    private func chapterList(_ media: SpokenMedia, _ edition: BookEdition) -> some View {
        let current = player.current?.itemId == edition.itemId ? chapters.lastIndex { $0.startSeconds <= player.position } : nil
        return VStack(alignment: .leading, spacing: 10) {
            Text(tr("books_work.chapters")).font(.title3.bold())
            LazyVStack(spacing: 10) {
                ForEach(Array(chapters.enumerated()), id: \.offset) { i, c in
                    TrackLine(number: String(i + 1), title: c.name(i), duration: MusicFormat.duration(c.startSeconds),
                              playing: current == i) { play(media, edition, at: c.startSeconds) }
                }
            }
        }
        .focusSection()
    }

    private func facts(_ book: BookDetail, _ edition: BookEdition?, _ progress: Double?) -> [String] {
        var facts = [book.authors.map(\.name).joined(separator: ", ")]
        if let narrators = edition?.narrators, !narrators.isEmpty {
            facts.append(tr("books_work.narrated_by") + " " + narrators.map(\.name).joined(separator: ", "))
        }
        if let s = book.series.first {
            facts.append(s.positionLabel.map { trp("books_work.volume_of", ["n": $0, "series": s.name]) }
                ?? trp("books_work.in_series", ["series": s.name]))
        }
        if let d = edition?.durationSeconds { facts.append(MusicFormat.duration(d)) }
        if let progress { facts.append(trp("books_work.progress", ["percent": String(Int(progress * 100))])) }
        return facts.filter { !$0.isEmpty }
    }

    private func play(_ media: SpokenMedia, _ edition: BookEdition, at start: Double? = nil) {
        guard let track = SpokenLoader.track(media, itemId: edition.itemId) else { return }
        player.playSpoken(track, startAt: start)
        onPlaying()
    }

    private func load() async {
        failed = false
        if let fresh = try? await SpokenLoader.media(mediaId) { media = fresh } else { failed = media == nil }
    }
}
