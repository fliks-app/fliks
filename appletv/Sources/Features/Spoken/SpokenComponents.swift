import SwiftUI

/// Cover, title, facts and the page's actions.
struct SpokenHeader<Actions: View>: View {
    let cover: String?
    let title: String
    let facts: [String]
    let overview: String?
    @ViewBuilder let actions: () -> Actions

    var body: some View {
        HStack(alignment: .top, spacing: 48) {
            PosterImage(path: cover, size: .full)
                .frame(width: 380, height: 380)
                .clipShape(RoundedRectangle(cornerRadius: 12))
            VStack(alignment: .leading, spacing: 18) {
                Text(title).font(.system(size: 48, weight: .bold)).lineLimit(2)
                Text(facts.joined(separator: " · ")).font(.callout).foregroundStyle(.secondary)
                if let overview, !overview.isEmpty {
                    Text(overview).font(.body).lineLimit(4).frame(maxWidth: 900, alignment: .leading)
                }
                HStack(spacing: 24, content: actions)
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
        .focusSection()
    }
}

struct SpokenFailure: View {
    let retry: () async -> Void

    var body: some View {
        VStack(spacing: 20) {
            Text(tr("media_detail.load_error")).font(.title3)
            Button(tr("common.retry")) { Task { await retry() } }
        }
        .frame(maxWidth: .infinity, maxHeight: .infinity)
    }
}

extension Chapter {
    /// Its title, else "Chapter n" for the one at `index`.
    @MainActor func name(_ index: Int) -> String {
        title.flatMap { $0.isEmpty ? nil : $0 } ?? trp("audio_player.chapter_n", ["n": String(index + 1)])
    }
}
