import TVServices

final class ContentProvider: TVTopShelfContentProvider {
    /// Nil falls back to the app's static Top Shelf image.
    override func loadTopShelfContent() async -> (any TVTopShelfContent)? {
        guard let snapshot = TopShelfSnapshot.load() else { return nil }
        let sections = snapshot.sections.filter { !$0.items.isEmpty }.map { section in
            let collection = TVTopShelfItemCollection(items: section.items.map { item(for: $0, poster: section.poster) })
            collection.title = section.title
            return collection
        }
        return sections.isEmpty ? nil : TVTopShelfSectionedContent(sections: sections)
    }

    private func item(for entry: TopShelfSnapshot.Item, poster: Bool) -> TVTopShelfSectionedItem {
        let item = TVTopShelfSectionedItem(identifier: entry.id)
        item.title = entry.title
        item.imageShape = poster ? .poster : .hdtv
        item.setImageURL(entry.imageURL, for: [.screenScale1x, .screenScale2x])
        if let progress = entry.progress { item.playbackProgress = progress }
        item.playAction = TVTopShelfAction(url: entry.playURL)
        item.displayAction = TVTopShelfAction(url: entry.displayURL)
        return item
    }
}
