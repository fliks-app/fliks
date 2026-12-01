import Foundation
import Capacitor

/// Downloads a URL to a file URI inside the app sandbox; the file appears only once complete.
@objc(FileDownloadPlugin)
public class FileDownloadPlugin: CAPPlugin, CAPBridgedPlugin {
    public let identifier = "FileDownloadPlugin"
    public let jsName = "FileDownload"
    public let pluginMethods: [CAPPluginMethod] = [
        CAPPluginMethod(name: "download", returnType: CAPPluginReturnPromise),
    ]

    @objc func download(_ call: CAPPluginCall) {
        guard let urlString = call.getString("url"), let url = URL(string: urlString),
              ["http", "https"].contains(url.scheme?.lowercased()),
              let target = call.getString("path").flatMap({ URL(string: $0) }), target.isFileURL
        else { return call.reject("Invalid url or path") }
        var last = -1
        FileDownloadJob(
            url: url,
            target: target,
            onProgress: { [weak self] bytes, total in
                let pct = total > 0 ? Int(100 * bytes / total) : -1
                guard pct != last else { return }
                last = pct
                self?.notifyListeners("progress", data: ["url": urlString, "bytes": bytes, "total": total])
            },
            onDone: { error in
                if let error = error { call.reject("Could not download the file", nil, error) } else { call.resolve() }
            }
        ).start()
    }
}

/// One download on its own session, which retains this delegate until it finishes.
private final class FileDownloadJob: NSObject, URLSessionDownloadDelegate {
    private let url: URL
    private let target: URL
    private let onProgress: (Int64, Int64) -> Void
    private let onDone: (Error?) -> Void
    private var failure: Error?

    init(url: URL, target: URL, onProgress: @escaping (Int64, Int64) -> Void, onDone: @escaping (Error?) -> Void) {
        self.url = url
        self.target = target
        self.onProgress = onProgress
        self.onDone = onDone
    }

    func start() {
        let session = URLSession(configuration: .ephemeral, delegate: self, delegateQueue: nil)
        session.downloadTask(with: url).resume()
        session.finishTasksAndInvalidate()
    }

    func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask, didWriteData _: Int64,
                    totalBytesWritten: Int64, totalBytesExpectedToWrite: Int64) {
        onProgress(totalBytesWritten, totalBytesExpectedToWrite)
    }

    func urlSession(_ session: URLSession, downloadTask: URLSessionDownloadTask, didFinishDownloadingTo location: URL) {
        guard let status = (downloadTask.response as? HTTPURLResponse)?.statusCode, (200..<300).contains(status) else {
            failure = URLError(.badServerResponse)
            return
        }
        do {
            let fm = FileManager.default
            try fm.createDirectory(at: target.deletingLastPathComponent(), withIntermediateDirectories: true)
            try? fm.removeItem(at: target)
            try fm.moveItem(at: location, to: target)
        } catch {
            failure = error
        }
    }

    func urlSession(_ session: URLSession, task: URLSessionTask, didCompleteWithError error: Error?) {
        onDone(error ?? failure)
    }
}
