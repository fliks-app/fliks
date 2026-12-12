import SwiftUI

/// The next rows of the party's programme and the sing requests on their way, under the karaoke stage, each with
/// its singer, and the invite link as a QR code for guests to add songs; hidden while there is nothing to show.
struct KaraokeQueueView: View {
    @State private var party = PartyService.shared

    private func singer(_ row: PartyItem) -> String {
        guard let id = row.addedBy else { return "" }
        if let m = party.members.first(where: { $0.userId == id }) { return m.username }
        if let g = party.party?.guests?.first(where: { $0.userId == id }) { return g.username }
        return party.party?.host.userId == id ? party.party?.host.username ?? "" : ""
    }

    private var inviteLink: String? {
        party.party?.inviteToken.map { ServerStore.shared.resolveUrl("/party/\($0)") }
    }

    private func entry(_ title: String, _ singer: String, _ status: String? = nil) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(title).font(.callout.bold()).lineLimit(1)
            Text([singer, status].compactMap { $0 }.filter { !$0.isEmpty }.joined(separator: " · "))
                .font(.caption).foregroundStyle(.secondary).lineLimit(1)
        }
        .frame(maxWidth: 360, alignment: .leading)
    }

    var body: some View {
        let rows = party.upNext
        let requests = party.pendingRequests
        let qr = inviteLink.flatMap(qrImage)
        if !rows.isEmpty || !requests.isEmpty || qr != nil {
            HStack(alignment: .top, spacing: 40) {
                VStack(alignment: .leading, spacing: 14) {
                    Text(tr("party.programme")).font(.headline)
                    HStack(spacing: 40) {
                        ForEach(rows) { row in entry(row.shownTitle, singer(row)) }
                        ForEach(requests) { r in entry(r.title, r.by.username, r.statusText) }
                    }
                }
                if let qr {
                    VStack(spacing: 6) {
                        qr.interpolation(.none).resizable().frame(width: 120, height: 120)
                        Text(tr("karaoke.request.scan")).font(.caption).foregroundStyle(.secondary)
                    }
                }
            }
            .task(id: party.party?.id) { await party.loadKaraokeRequests() }
        }
    }
}
