import Capacitor
import UIKit

/// Keeps the launch screen over the web app until its first page has rendered, then fades it.
@objc(LaunchScreenPlugin)
public class LaunchScreenPlugin: CAPPlugin, CAPBridgedPlugin {
    public let identifier = "LaunchScreenPlugin"
    public let jsName = "LaunchScreen"
    public let pluginMethods: [CAPPluginMethod] = [
        CAPPluginMethod(name: "hide", returnType: CAPPluginReturnPromise),
    ]

    private var cover: UIView?

    override public func load() {
        guard let parent = bridge?.viewController?.view,
              let view = UIStoryboard(name: "LaunchScreen", bundle: nil).instantiateInitialViewController()?.view
        else { return }
        view.frame = parent.bounds
        view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        parent.addSubview(view)
        cover = view
    }

    @objc func hide(_ call: CAPPluginCall) {
        DispatchQueue.main.async { [weak self] in
            if let view = self?.cover {
                self?.cover = nil
                UIView.animate(withDuration: 0.2, animations: { view.alpha = 0 }) { _ in view.removeFromSuperview() }
            }
            call.resolve()
        }
    }
}
