import Foundation

/// A sing request: a song on its way to the party's programme (`karaoke.request_changed`, `GET /api/karaoke/requests`).
struct KaraokeRequest: Decodable, Identifiable, Equatable {
    struct By: Decodable, Equatable { let username: String }

    let id: Int
    let partyId: Int?
    let title: String
    let by: By
    let state: String
    let progress: Int?

    /// Still on its way to the queue; an ended one is not listed.
    var isPending: Bool { ["searching", "approval", "downloading", "preparing"].contains(state) }

    /// The state in words, with its percent while one is known.
    var statusText: String {
        let word = tr("karaoke.request.state.\(state)")
        guard let progress, state == "downloading" || state == "preparing" else { return word }
        return "\(word) \(progress) %"
    }

    /// `row` replaces the request of the same id, else joins the list.
    static func merging(_ list: [KaraokeRequest], _ row: KaraokeRequest) -> [KaraokeRequest] {
        guard let i = list.firstIndex(where: { $0.id == row.id }) else { return list + [row] }
        var next = list
        next[i] = row
        return next
    }

    struct Page: Decodable { let data: [KaraokeRequest] }
}
