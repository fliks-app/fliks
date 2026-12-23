import Foundation

/// What the Top Shelf shows, written by the app into the App Group: the extension does no network or auth.
struct TopShelfSnapshot: Codable, Equatable {
    struct Item: Codable, Equatable {
        let id: String
        let title: String
        let imageURL: URL?
        /// 0 to 1.
        let progress: Double?
        let playURL: URL
        let displayURL: URL
    }

    struct Section: Codable, Equatable {
        let title: String
        let poster: Bool
        let items: [Item]
    }

    let sections: [Section]

    /// UserDefaults: tvOS lets an app write no file at the root of a shared container.
    private static let key = "topShelf"
    private static var defaults: UserDefaults? {
        (Bundle.main.object(forInfoDictionaryKey: "FliksAppGroup") as? String).flatMap(UserDefaults.init(suiteName:))
    }

    static func load() -> TopShelfSnapshot? {
        defaults?.data(forKey: key).flatMap { try? JSONDecoder().decode(TopShelfSnapshot.self, from: $0) }
    }

    /// False when nothing changed.
    static func save(_ snapshot: TopShelfSnapshot?) -> Bool {
        guard load() != snapshot else { return false }
        defaults?.set(snapshot.flatMap { try? JSONEncoder().encode($0) }, forKey: key)
        return true
    }
}
