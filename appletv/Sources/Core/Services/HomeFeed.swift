/// The home rows also shown on the Top Shelf.
enum HomeFeed {
    static func continueWatching() async throws -> [ContinueWatchingItem] {
        try await APIClient.shared.list("/api/playback/continue-watching")
    }

    static func recentlyAdded(libraryId: Int?, mode: RecentlyAddedMode) async throws -> [Media] {
        var query = ["mode": mode.rawValue, "limit": "20", "excludeWatched": "true"]
        if let libraryId { query["libraryId"] = String(libraryId) }
        let items: [Media] = try await APIClient.shared.list("/api/media/recently-added", query: query)
        return items.filter(\.type.isPlayable)
    }
}
