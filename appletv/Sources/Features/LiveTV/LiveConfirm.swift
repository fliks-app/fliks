import UIKit

/// An alert over whatever is on screen: record buttons sit on cards, sheets and the system player.
@MainActor
enum LiveConfirm {
    private static var asking = false

    static func delete(_ title: String) async -> Bool {
        // A second press while the first one is being asked answers nothing.
        guard !asking else { return false }
        asking = true
        defer { asking = false }
        // A context menu is still closing when its action runs.
        try? await Task.sleep(for: .milliseconds(500))
        let window = UIApplication.shared.connectedScenes.compactMap { ($0 as? UIWindowScene)?.keyWindow }.first
        guard var top = window?.rootViewController else { return false }
        while let next = top.presentedViewController, !next.isBeingDismissed { top = next }
        return await withCheckedContinuation { answer in
            let alert = UIAlertController(title: tr("liveTv.recordings.delete_title"), message: title,
                                          preferredStyle: .alert)
            alert.addAction(UIAlertAction(title: tr("common.cancel"), style: .cancel) { _ in answer.resume(returning: false) })
            alert.addAction(UIAlertAction(title: tr("common.delete"), style: .destructive) { _ in
                answer.resume(returning: true)
            })
            top.present(alert, animated: true)
        }
    }
}
