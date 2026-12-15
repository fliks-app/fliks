import Foundation

/// Singer order and the melody lane's notes, mirroring `client/src/app/core/services/karaoke/`.
enum Karaoke {
    static let guideVocalLevel: Float = 0.25
}

extension StructuredLyrics {
    /// Agents that sing: a duet has two or more, a background or group agent never takes a side.
    var sides: [String] { (agents ?? []).filter { $0.role == "main" || $0.role == "voice" }.map(\.id) }
}

struct QueueEntry: Equatable {
    var id: Int
    var singerId: Int
}

/// Round-robin: every singer's n-th song plays before anyone's (n+1)-th. Inside a round the singer who
/// sang least recently goes first (`lastSung`: singer id to the time of their last song), then the one
/// whose song was put forward first.
func orderQueue(_ entries: [QueueEntry], lastSung: [Int: Double] = [:]) -> [QueueEntry] {
    var rank: [Int: Int] = [:], first: [Int: Int] = [:]
    let ranked = entries.enumerated().map { i, e -> (e: QueueEntry, r: Int, i: Int) in
        let r = rank[e.singerId, default: 0]
        rank[e.singerId] = r + 1
        if first[e.singerId] == nil { first[e.singerId] = i }
        return (e, r, i)
    }
    return ranked.sorted {
        if $0.r != $1.r { return $0.r < $1.r }
        let a = lastSung[$0.e.singerId] ?? -.infinity, b = lastSung[$1.e.singerId] ?? -.infinity
        if a != b { return a < b }
        if first[$0.e.singerId]! != first[$1.e.singerId]! { return first[$0.e.singerId]! < first[$1.e.singerId]! }
        return $0.i < $1.i
    }.map(\.e)
}

// MARK: - Pitch lane

struct LaneNote {
    var start: Double
    var end: Double
    /// Pitch class 0..<12 (octave folded, fractional).
    var fold: Double
    var golden: Bool
    var agentId: String?
}

extension StructuredLyrics {
    /// Pitched cues whose span meets `[from, to]` (lyrics time, ms).
    func laneNotes(from: Double, to: Double) -> [LaneNote] {
        (cueLine ?? []).filter { Double($0.end) >= from && Double($0.start) <= to }.flatMap { l in
            l.cue.compactMap { c -> LaneNote? in
                guard let p = c.pitch, Double(c.end) > from, Double(c.start) < to else { return nil }
                return LaneNote(start: Double(c.start), end: Double(c.end), fold: (p.truncatingRemainder(dividingBy: 12) + 12).truncatingRemainder(dividingBy: 12),
                                golden: c.golden == true, agentId: l.agentId)
            }
        }
    }
}
