import Foundation
import TVServices

/// Keeps the Top Shelf on the rows of the signed-in account.
@MainActor
enum TopShelfPublisher {
    static func refresh() async {
        guard AuthService.shared.state == .signedIn else { return }
        let scope = ZoneCache.scope
        // Artwork URLs depend on what the server supports.
        await ServerVersion.shared.refresh()
        do {
            async let watching = HomeFeed.continueWatching()
            async let recent = HomeFeed.recentlyAdded(libraryId: nil, mode: HomeSettingsStore.shared.settings.recentlyAddedMode)
            let snapshot = try await TopShelfSnapshot(sections: [continueSection(watching), recentSection(recent)])
            // The account changed meanwhile: these rows are no longer its own.
            guard scope == ZoneCache.scope else { return }
            publish(snapshot)
        } catch {
            Log.zones.error("top shelf refresh failed: \(String(describing: error), privacy: .public)")
        }
    }

    static func clear() { publish(nil) }

    private static func publish(_ snapshot: TopShelfSnapshot?) {
        if TopShelfSnapshot.save(snapshot) { TVTopShelfContentProvider.topShelfContentDidChange() }
    }

    private static func continueSection(_ items: [ContinueWatchingItem]) -> TopShelfSnapshot.Section {
        .init(title: tr("home.continue_watching"), poster: false, items: items.map { item in
            .init(id: "continue-\(item.id)",
                  title: [item.mediaTitle, item.episodeLabel].compactMap { $0 }.joined(separator: " · "),
                  imageURL: url(item.stillUrl ?? item.fanartUrl ?? item.posterUrl),
                  progress: item.progressPercent / 100,
                  playURL: DeepLink.play(mediaId: item.mediaId, episodeId: item.episodeId, fileId: item.mediaFileId).url,
                  displayURL: DeepLink.open(mediaId: item.mediaId, episodeId: item.episodeId).url)
        })
    }

    private static func recentSection(_ items: [Media]) -> TopShelfSnapshot.Section {
        .init(title: tr("home.recent_media"), poster: true, items: items.map { media in
            // An album has no video to start: both buttons open its page.
            let album = media.type == .album
            let open = (album ? DeepLink.album(id: media.id) : .open(mediaId: media.id, episodeId: nil)).url
            let play = album ? open : DeepLink.play(mediaId: media.id, episodeId: nil, fileId: nil).url
            return .init(id: "recent-\(media.id)", title: media.title, imageURL: url(media.posterUrl),
                         progress: nil, playURL: play, displayURL: open)
        })
    }

    private static func url(_ path: String?) -> URL? {
        ImageURL.build(path).flatMap(URL.init(string:))
    }
}
