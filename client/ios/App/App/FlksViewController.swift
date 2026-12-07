import UIKit
import Capacitor

class FlksViewController: CAPBridgeViewController, UIGestureRecognizerDelegate {

    /// While immersive (the player), the first bottom-edge swipe goes to the page (the reaction row), the second to iOS.
    private var deferBottomEdge = false
    private let longPressHaptic = UIImpactFeedbackGenerator(style: .medium)

    override var preferredScreenEdgesDeferringSystemGestures: UIRectEdge {
        deferBottomEdge ? .bottom : []
    }

    override func viewDidLoad() {
        super.viewDidLoad()
        #if DEBUG
        if #available(iOS 16.4, *) {
            webView?.isInspectable = true
        }
        #endif
        // WKWebView fires no contextmenu on a long-press; send the one Android's WebView does.
        let press = UILongPressGestureRecognizer(target: self, action: #selector(longPressed(_:)))
        press.cancelsTouchesInView = false
        press.allowedTouchTypes = [UITouch.TouchType.direct.rawValue as NSNumber]
        press.delegate = self
        webView?.addGestureRecognizer(press)
    }

    @objc private func longPressed(_ press: UILongPressGestureRecognizer) {
        guard press.state == .began, let webView else { return }
        let p = press.location(in: webView)
        let js = """
        (() => { const v = window.visualViewport;
          const x = \(p.x) + (v?.offsetLeft ?? 0), y = \(p.y) + (v?.offsetTop ?? 0);
          const t = document.elementFromPoint(x, y);
          return !!t && !t.dispatchEvent(new MouseEvent('contextmenu',
            { bubbles: true, cancelable: true, clientX: x, clientY: y })); })()
        """
        webView.evaluateJavaScript(js) { [weak self] handled, _ in
            if handled as? Bool == true { self?.longPressHaptic.impactOccurred() }
        }
    }

    // A touch that stops a fling is not a press.
    func gestureRecognizer(_ gestureRecognizer: UIGestureRecognizer, shouldReceive touch: UITouch) -> Bool {
        guard let view = touch.view else { return true }
        return !sequence(first: view, next: \.superview).contains { ($0 as? UIScrollView)?.isDecelerating == true }
    }

    // A drag fails the press through allowableMovement; excluding scroll pans would also kill hold-then-scroll.
    func gestureRecognizer(
        _ gestureRecognizer: UIGestureRecognizer,
        shouldRecognizeSimultaneouslyWith other: UIGestureRecognizer
    ) -> Bool {
        true
    }

    // CAPBridgeViewController answers this from a static Info.plist list, so the
    // OrientationPlugin's dynamic mask would be ignored. Read the mask here — the
    // view-controller level is the orientation authority iOS re-queries on
    // setNeedsUpdateOfSupportedInterfaceOrientations.
    override var supportedInterfaceOrientations: UIInterfaceOrientationMask {
        return (UIApplication.shared.delegate as? AppDelegate)?.orientationLock ?? .allButUpsideDown
    }

    override open func capacitorDidLoad() {
        bridge?.registerPluginInstance(NativePlayerPlugin())
        bridge?.registerPluginInstance(AudioPlayerPlugin())
        bridge?.registerPluginInstance(HdrPlugin())
        bridge?.registerPluginInstance(AudioCapabilitiesPlugin())
        bridge?.registerPluginInstance(VideoCapabilitiesPlugin())
        bridge?.registerPluginInstance(ImmersivePlugin())
        bridge?.registerPluginInstance(OrientationPlugin())
        bridge?.registerPluginInstance(KaraokeMicPlugin())
        bridge?.registerPluginInstance(PipPlugin())
        bridge?.registerPluginInstance(CastPlugin())
        bridge?.registerPluginInstance(DownloadPlugin())
        bridge?.registerPluginInstance(BackGesturePlugin())
        bridge?.registerPluginInstance(AirPlayPlugin())
        bridge?.registerPluginInstance(SaveFilePlugin())
        bridge?.registerPluginInstance(FileDownloadPlugin())
        bridge?.registerPluginInstance(WebAuthPlugin())
        bridge?.registerPluginInstance(CalendarPlugin())
        bridge?.registerPluginInstance(RemoteNotificationPlugin())
        bridge?.registerPluginInstance(PushPlugin())
        bridge?.registerPluginInstance(SessionVaultPlugin())
    }

    func updateStatusBar(hidden: Bool) {
        setStatusBarVisible(!hidden)
        deferBottomEdge = hidden
        setNeedsUpdateOfScreenEdgesDeferringSystemGestures()
        // Toggle home indicator via JS bridge call to SystemBars plugin
        let method = hidden ? "hide" : "show"
        let js = "window.Capacitor?.Plugins?.SystemBars?.\(method)({ bar: 'NavigationBar' })"
        webView?.evaluateJavaScript(js)
    }

    func updateStatusBarStyle(light: Bool) {
        setStatusBarStyle(light ? .darkContent : .lightContent)
    }
}
