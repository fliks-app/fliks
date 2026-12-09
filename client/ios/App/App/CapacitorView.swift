import SwiftUI

struct CapacitorView: UIViewControllerRepresentable {
    // A CarPlay launch may have created the bridge already: adopt it instead of a second one.
    func makeUIViewController(context: Context) -> FlksViewController {
        defer { CarPlayHost.headless = nil }
        return CarPlayHost.headless ?? FlksViewController()
    }

    func updateUIViewController(_ vc: FlksViewController, context: Context) {}
}
