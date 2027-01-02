import SwiftUI

extension HomeSettingsStore {
    /// The zones on offer to the signed-in account, in `order`, the effective one by default.
    @MainActor
    func zones(_ order: [HomeSectionPref]? = nil) -> [ResolvedHomeSection] {
        let perms = AuthService.shared.currentUser?.permissions ?? []
        return resolve(libraries: LibraryStore.shared.visible,
                       requestsAllowed: perms.contains("requests.create") || perms.contains("requests.manage"),
                       partiesSupported: PartyService.shared.partiesSupported,
                       queueSupported: WatchQueueStore.shared.offered, order: order)
    }
}

/// An invisible stop for the focus: a move that lands here runs `action`.
struct ZoneEdge: View {
    /// Off while the focus is elsewhere, or it could land here from another row.
    let enabled: Bool
    var action: () -> Void
    @FocusState private var focused: Bool

    var body: some View {
        // Not 0: a fully transparent view takes no focus.
        Color.white.opacity(0.011)
            .frame(width: 20, height: 140)
            .focusable(enabled || focused)
            .focused($focused)
            .onChange(of: focused) { if $1 { action() } }
            .accessibilityHidden(true)
    }
}

/// What has the focus among the controls of Home's edit mode.
enum ZoneSpot: Hashable { case selector(String), hide(String), add, options, customize }

/// The round up/down button on the left of a zone.
struct ZoneSelector: View {
    var held = false
    var action: () -> Void

    var body: some View {
        Button(action: action) {
            Image(systemName: held ? "arrow.up.and.down" : "chevron.up.chevron.down")
        }
        .buttonStyle(.bordered)
        .buttonBorderShape(.circle)
        .accessibilityLabel(tr("home_settings.drag"))
    }
}

/// The round minus button hiding a zone.
struct ZoneHideButton: View {
    var action: () -> Void

    var body: some View {
        Button(action: action) { Image(systemName: "minus") }
            .buttonStyle(.bordered)
            .buttonBorderShape(.circle)
            .accessibilityLabel(tr("home_settings.hide_zone"))
    }
}

/// What the home shows besides its zones: what follows the account everywhere, then the ranking.
struct HomeOptionsView: View {
    @Environment(HomeSettingsStore.self) private var homeSettings
    @Environment(LibraryStore.self) private var libraries

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 40) {
                Text(tr("home_settings.options")).font(.title2.bold())
                VStack(alignment: .leading, spacing: 14) {
                    Text(tr("app_settings.all_devices")).font(.title3.bold())
                    if ServerVersion.shared.supports("7.10.0") {
                        Toggle(tr("home_settings.sync"), isOn: Binding(get: { homeSettings.synced },
                                                                       set: { homeSettings.setSync($0) }))
                            .frame(width: 900)
                    }
                    if !libraries.all.isEmpty {
                        Text(tr("home_settings.libraries_title")).font(.headline)
                        LibraryOrderEditor()
                    }
                }
                .focusSection()
                VStack(alignment: .leading, spacing: 14) {
                    Text(tr("home_settings.recently_added_mode")).font(.title3.bold())
                    Text(tr("home_settings.recently_added_mode_hint")).font(.callout).foregroundStyle(.secondary)
                    HStack(spacing: 16) {
                        modeButton(.media, tr("home_settings.mode_media"))
                        modeButton(.file, tr("home_settings.mode_file"))
                        modeButton(.both, tr("home_settings.mode_both"))
                    }
                }
                .focusSection()
            }
            .padding(60)
            .frame(maxWidth: .infinity, alignment: .leading)
        }
    }

    private func modeButton(_ mode: RecentlyAddedMode, _ label: String) -> some View {
        Button(label) { homeSettings.setMode(mode) }
            .selectableButtonStyle(homeSettings.settings.recentlyAddedMode == mode)
    }
}
