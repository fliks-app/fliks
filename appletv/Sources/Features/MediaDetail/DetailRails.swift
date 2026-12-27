import SwiftUI

/// Poster rail of related titles (similar movies, a collection).
struct RelatedRail: View {
    let title: String
    let items: [RelatedMedia]
    let onSelect: (_ mediaId: Int) -> Void

    var body: some View {
        if !items.isEmpty {
            Rail(title: title, items: items) { item in
                MediaCard(imagePath: item.posterUrl, title: item.title, subtitle: item.year.map(String.init),
                          backdropPath: item.fanartUrl, mediaId: item.id, kind: .movie, missing: !item.hasFile) {
                    onSelect(item.id)
                }
            }
        }
    }
}

struct CastRail: View {
    let cast: [MediaCastEntry]

    var body: some View {
        if !cast.isEmpty {
            Rail(title: tr("media_detail.cast"), items: cast) { entry in
                CastCard(imagePath: entry.person.avatarUrl, name: entry.person.name, character: entry.character)
            }
        }
    }
}
