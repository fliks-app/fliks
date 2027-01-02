import Foundation

/// Postgres' `postmaster.pid`, read by line number: empty lines count.
struct PidFile {
    private let lines: [Substring]

    init(_ text: String) { lines = text.split(separator: "\n", omittingEmptySubsequences: false) }

    private func line(_ index: Int) -> String? {
        index < lines.count ? lines[index].trimmingCharacters(in: .whitespaces) : nil
    }

    var pid: Int32? { line(0).flatMap { Int32($0) } }
    var startTime: Int? { line(2).flatMap { Int($0) } }
    var status: String? { line(7) }

    /// A process started after the file's postmaster did took over its pid.
    func names(processStartedAt: Int) -> Bool {
        startTime.map { processStartedAt <= $0 + 2 } ?? false
    }
}
