import UIKit
import Capacitor
import AVFoundation
import GoogleCast
import UserNotifications

class AppDelegate: NSObject, UIApplicationDelegate, UNUserNotificationCenterDelegate {

    // Supported interface orientations for the whole window. Defaults to free
    // rotation; OrientationPlugin narrows it to landscape while the video player
    // is open (see OrientationPlugin.swift) and widens it back on exit.
    var orientationLock: UIInterfaceOrientationMask = .allButUpsideDown

    func application(_ application: UIApplication, supportedInterfaceOrientationsFor window: UIWindow?) -> UIInterfaceOrientationMask {
        return orientationLock
    }

    func application(_ application: UIApplication, didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]?) -> Bool {
        // Present download completion banners even while the app is foregrounded
        // (default iOS behaviour suppresses them when the app is active).
        UNUserNotificationCenter.current().delegate = self
        StoredSessions.launch()
        PushNotifications.start()

        // Initialize Google Cast SDK early (required for device discovery)
        let castAppId = Bundle.main.object(forInfoDictionaryKey: "FliksCastAppId") as? String ?? "66BF4DAE"
        let castOptions = GCKCastOptions(discoveryCriteria:
            GCKDiscoveryCriteria(applicationID: castAppId))
        castOptions.disableDiscoveryAutostart = false
        // Session resumption at launch needs the device found before any Cast button is tapped.
        castOptions.startDiscoveryAfterFirstTapOnCastButton = false
        GCKCastContext.setSharedInstanceWith(castOptions)

        // Enable Cast SDK logging for debug
        #if DEBUG
        let logFilter = GCKLoggerFilter()
        logFilter.minimumLevel = .verbose
        GCKLogger.sharedInstance().filter = logFilter
        GCKLogger.sharedInstance().loggingEnabled = true
        #endif

        GCKCastContext.sharedInstance().discoveryManager.startDiscovery()
        print("[Cast] Discovery started, state=\(GCKCastContext.sharedInstance().discoveryManager.discoveryState.rawValue)")

        return true
    }

    // iOS relaunches the app in the background when our background download
    // session has events to deliver. Stash the completion handler so the
    // DownloadPlugin's session delegate can call it once all events are flushed
    // (urlSessionDidFinishEvents). Not calling it makes the OS throttle us.
    func application(
        _ application: UIApplication,
        handleEventsForBackgroundURLSession identifier: String,
        completionHandler: @escaping () -> Void
    ) {
        guard identifier == BackgroundDownloadCompletion.sessionIdentifier else {
            completionHandler()
            return
        }
        BackgroundDownloadCompletion.handler = completionHandler
        // Only DownloadPlugin.load() recreates the session, and that waits on the
        // Capacitor bridge coming up. If the bridge never gets there the handler
        // stays unanswered and the OS throttles every later transfer, so answer
        // it ourselves once the launch window has had its chance.
        DispatchQueue.main.asyncAfter(deadline: .now() + 20) {
            BackgroundDownloadCompletion.handler?()
            BackgroundDownloadCompletion.handler = nil
        }
    }

    // Show download banners (and pushes of other sessions) as alerts while the app is in the foreground.
    func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        willPresent notification: UNNotification,
        withCompletionHandler completionHandler: @escaping (UNNotificationPresentationOptions) -> Void
    ) {
        completionHandler(PushNotifications.presentation(notification))
    }

    func application(_ application: UIApplication, didRegisterForRemoteNotificationsWithDeviceToken deviceToken: Data) {
        PushPlugin.didRegister(token: deviceToken)
    }

    // Tapping a download banner opens the downloads page.
    func userNotificationCenter(
        _ center: UNUserNotificationCenter,
        didReceive response: UNNotificationResponse,
        withCompletionHandler completionHandler: @escaping () -> Void
    ) {
        if response.notification.request.content.userInfo["openDownloads"] as? Bool == true {
            DownloadPlugin.openDownloads()
        }
        Task {
            await PushNotifications.respond(response)
            completionHandler()
        }
    }

    func application(_ application: UIApplication,
                     configurationForConnecting connectingSceneSession: UISceneSession,
                     options: UIScene.ConnectionOptions) -> UISceneConfiguration {
        if connectingSceneSession.role == .carTemplateApplication {
            let config = UISceneConfiguration(name: "CarPlay", sessionRole: connectingSceneSession.role)
            config.delegateClass = CarPlaySceneDelegate.self
            return config
        }
        let config = UISceneConfiguration(name: nil, sessionRole: connectingSceneSession.role)
        config.delegateClass = SceneDelegate.self
        return config
    }

}
