import SwiftUI

/// Onboarding gate: not-configured -> setup, configured+signed-out -> user
/// picker (+ quick-connect/login routes), signed-in -> the real app shell
/// (sidebar + Home + detail routes), keeping P2's gate intact.
struct RootView: View {
    @State private var auth = AuthService.shared
    @State private var server = ServerStore.shared
    @State private var wasBackgrounded = false
    @State private var settings = AppSettingsStore.shared
    @State private var locale = LocaleStore.shared
    @State private var homeSettings = HomeSettingsStore.shared
    @State private var backdrop = Backdrop()
    @State private var homeRefresh = HomeRefresh.shared
    @State private var watched = WatchedStore.shared
    @State private var libraryStore = LibraryStore.shared
    @State private var playlistPicker = PlaylistPicker.shared
    @State private var party = PartyService.shared
    @State private var remote = RemoteControlService.shared
    @State private var toasts = NotificationToastService.shared
    @State private var path: [Route] = []
    @State private var queueOpen = false
    /// Closing the panel then lands on the page, not back on the open rail.
    @State private var queueFromRail = false
    /// Runs once the queue panel is gone: the party sheet cannot present over it.
    @State private var afterQueue: (() -> Void)?
    /// Raised when a player replaces the stack: one on top keeps its identity, and would not load the new file.
    @State private var playerReplacements = 0
    /// A Top Shelf link waiting for the session to be restored.
    @State private var deepLink: DeepLink?
    @FocusState private var railFocus: String?
    /// Off while focus is handed to the page: a focusable rail would win the focus engine's pick.
    @State private var railEnabled = false
    @Namespace private var shell
    @Environment(\.resetFocus) private var resetFocus
    @Environment(\.scenePhase) private var scenePhase

    var body: some View {
        content
            .overlay(alignment: .bottom) { PartyNotice() }
            .task {
                if server.isConfigured { await auth.bootstrap() }
            }
            .task(id: auth.state) {
                if auth.state == .signedIn { await watched.loadOverview() }
                updateRemotePolling()
                updateToastStream()
                await TopShelfPublisher.refresh()
            }
            .task(id: homeRefresh.tick) {
                if auth.state == .signedIn { await watched.loadOverview() }
            }
            .onChange(of: scenePhase) { _, new in
                updateRemotePolling()
                updateToastStream()
                if new == .background {
                    wasBackgrounded = true
                    publishTopShelf()
                }
                // A wake goes background, inactive, active: what moved meanwhile (the phone's progress, the server's version) shows now.
                if new == .active, wasBackgrounded {
                    wasBackgrounded = false
                    if auth.state == .signedIn {
                        homeRefresh.bump()
                        Task { await ServerVersion.shared.refresh() }
                        // A synced home layout may have moved on another device.
                        Task { await auth.validateActiveSession() }
                    }
                }
            }
            .onOpenURL { url in
                deepLink = DeepLink(url)
                openDeepLink()
            }
            .onChange(of: locale.lang) { _, _ in
                toasts.stop()
                updateToastStream()
            }
            .onChange(of: party.active) { _, active in if !active { MusicPartyDriver.shared.detach() } }
            .onAppear {
                ToastWindow.shared.install(service: toasts)
                RemoteControlService.shared.onLoadRequested = { mediaFileId, mediaId, episodeId, startAt, startPaused, tracks in
                    let handover = handover()
                    playerReplacements += 1
                    // Same "reset then push" the auth-state transition above uses -
                    // a remote `load` always replaces whatever is on screen.
                    path = []
                    path.append(Route.player(mediaFileId: mediaFileId, mediaId: mediaId,
                                              episodeId: episodeId, startAt: startAt, startPaused: startPaused,
                                              launch: tracks, handover: handover))
                }
                RemoteControlService.shared.onOpenMusic = {
                    path = []
                    path.append(Route.nowPlaying)
                }
                party.onOpenLobby = { _ in path.append(Route.partyLobby) }
                party.onGoHome = { path = [] }
                party.onOpenMusic = {
                    MusicPartyDriver.shared.attach()
                    if !MusicPlayer.shared.nowPlayingOpen { path.append(Route.nowPlaying) }
                }
                party.onOpenPlayer = { mediaFileId, mediaId, episodeId in
                    path.append(Route.player(mediaFileId: mediaFileId, mediaId: mediaId, episodeId: episodeId, startAt: 0))
                }
            }
            .fullScreenCover(item: Binding(get: { party.sheet }, set: { party.sheet = $0 })) { sheet in
                Group {
                    switch sheet {
                    case .invite: PartyInviteView()
                    case .settings: PartySettingsView()
                    case .chat: PartyChatView()
                    case .propose: PartyProposeView()
                    case .create: PartyCreateView()
                    case .programme: PartyProgrammeView()
                    }
                }
            }
            .fullScreenCover(isPresented: $queueOpen, onDismiss: {
                // An emptied queue took its opener with it, so tvOS would fall to the rail.
                if let afterQueue { afterQueue() } else if queueFromRail || WatchQueueStore.shared.rows.isEmpty { leaveRail() }
                afterQueue = nil
                queueFromRail = false
            }) {
                QueuePanel(
                    onPlay: { mediaFileId, mediaId, episodeId in
                        closeQueue {
                            path.append(Route.player(mediaFileId: mediaFileId, mediaId: mediaId,
                                                      episodeId: episodeId, startAt: nil))
                        }
                    },
                    onWatchTogether: { target in closeQueue { party.openCreate(target) } }
                )
            }
            // A remote load or a party moving on takes the page from under the panel.
            .onChange(of: path) { _, _ in queueOpen = false }
            .sheet(item: Binding(get: { playlistPicker.target },
                                 set: { playlistPicker.target = $0 })) { target in
                AddToPlaylistSheet(target: target) { playlistPicker.target = nil }
            }
            .onChange(of: auth.state) { _, newState in
                // Both edges start the stack fresh: signing out must not leave
                // an onboarding route behind, and signing in must not carry
                // one of those routes into the main shell's stack.
                if newState == .signedOut || newState == .signedIn {
                    path = []
                }
                openDeepLink()
            }
            .onChange(of: path.count) { _, count in
                // Back at the Home root — refetch dynamic zones so they reflect
                // anything that changed behind a pushed screen (e.g. playback).
                if count == 0 { homeRefresh.bump() }
            }
            // After the presentations: a cover or sheet only inherits the environment set outside it.
            .environment(auth)
            .environment(server)
            .environment(settings)
            .environment(locale)
            .environment(homeSettings)
            .environment(backdrop)
            .environment(homeRefresh)
            .environment(watched)
            .environment(libraryStore)
            .environment(playlistPicker)
            .environment(party)
            .id(locale.lang)
    }

    private func closeQueue(then action: @escaping () -> Void) {
        afterQueue = action
        queueOpen = false
    }

    /// What the player about to be replaced leaves; while it has not loaded, what its own request brought.
    private func handover() -> PlaybackHandover? {
        if let player = RemoteControlService.shared.activeCoordinator { return player.handover }
        if case let .player(_, _, _, _, _, _, pending) = path.last { return pending }
        return nil
    }

    private func openDeepLink() {
        guard auth.state == .signedIn, let link = deepLink else { return }
        deepLink = nil
        Task {
            var route = await link.route()
            if case let .player(mediaFileId, mediaId, episodeId, startAt, startPaused, launch, _) = route {
                route = .player(mediaFileId: mediaFileId, mediaId: mediaId, episodeId: episodeId, startAt: startAt,
                                startPaused: startPaused, launch: launch, handover: handover())
            }
            playerReplacements += 1
            path = [route]
            // The page loads under a focusable rail, which would otherwise take focus and open.
            if railShown { await handFocusToPage(after: .milliseconds(500)) }
        }
    }

    /// Leaving the app is when the Top Shelf shows: it takes what was just played.
    private func publishTopShelf() {
        let app = UIApplication.shared
        var background = UIBackgroundTaskIdentifier.invalid
        background = app.beginBackgroundTask { app.endBackgroundTask(background) }
        Task {
            // The player's pause save goes out as the app leaves.
            try? await Task.sleep(for: .seconds(1))
            await TopShelfPublisher.refresh()
            app.endBackgroundTask(background)
        }
    }

    /// The player, the music screen and the search (whose system header lays out for the full screen) take the whole screen.
    private var railShown: Bool {
        switch path.last {
        case .player, .livePlayer, .nowPlaying, .search: false
        default: true
        }
    }

    /// Back to the page item focus came from, else to the page's default.
    private func leaveRail() {
        Task { await handFocusToPage() }
    }

    /// Focus goes to the page's default item; the rail is disabled meanwhile, or it would win that pick.
    private func handFocusToPage(after delay: Duration = .zero) async {
        railEnabled = false
        // A page the rail just opened needs its push to land first.
        if delay > .zero { try? await Task.sleep(for: delay) }
        resetFocus(in: shell)
        try? await Task.sleep(for: .milliseconds(400))
        railEnabled = true
    }

    /// Inactive (Siri, system overlays) keeps the stream: only a background stops it.
    private func updateToastStream() {
        if scenePhase != .background, auth.state == .signedIn { toasts.start() } else { toasts.stop() }
    }

    /// Poll only while signed in and foregrounded: no point keeping a target
    /// controllable, or hitting the network, once the app is backgrounded.
    private func updateRemotePolling() {
        if scenePhase == .active, auth.state == .signedIn {
            RemoteControlService.shared.startPolling()
        } else {
            RemoteControlService.shared.stopPolling()
        }
    }

    @ViewBuilder private var content: some View {
        if !server.isConfigured {
            ServerSetupView()
        } else if auth.state == .connecting {
            ProgressView()
                .controlSize(.large)
                .frame(maxWidth: .infinity, maxHeight: .infinity)
        } else if auth.state == .signedIn {
            ZStack(alignment: .leading) {
                NavigationStack(path: $path) {
                    HomeView(
                        onSelectMedia: { path.append(Route.mediaDetail(id: $0)) },
                        onSelectEpisode: { path.append(Route.episodeDetail(mediaId: $0, episodeId: $1)) },
                        onSelectLibrary: { path.append(Route.library(id: $0)) },
                        onSelectPlaylist: { path.append(Route.playlistDetail(id: $0)) },
                        onOpenQueue: { queueOpen = true },
                        onSelectParty: { path.append(Route.partyDetail(id: $0)) },
                        onPlay: { path.append(Route.player(mediaFileId: $0, mediaId: $1, episodeId: $2, startAt: nil)) },
                        onOpenRail: { railFocus = "home" }
                    )
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    // Back on Home shows the rail first, then leaves the app (the system's own Back from the rail).
                    .onExitCommand(perform: railFocus == nil ? { railFocus = "home" } : nil)
                    .navigationDestination(for: Route.self) { route in
                        Group {
                        switch route {
                        case .libraries:
                            LibrariesView(onSelect: { path.append(Route.library(id: $0)) })
                        case let .library(id):
                            LibraryView(libraryId: id, onSelectMedia: { path.append(Route.forMedia($0, $1)) },
                                        onSelectArtist: { path.append(Route.artist(id: $0)) },
                                        onPlay: { path.append(Route.player(mediaFileId: $0, mediaId: $1, episodeId: $2,
                                                                           startAt: nil)) })
                        case let .mediaDetail(id):
                            MediaDetailView(
                                mediaId: id,
                                onPlay: { mediaFileId, episodeId, startAt in
                                    path.append(Route.player(mediaFileId: mediaFileId, mediaId: id,
                                                              episodeId: episodeId, startAt: startAt))
                                },
                                onSelectEpisode: { path.append(Route.episodeDetail(mediaId: id, episodeId: $0)) },
                                onSelectMedia: { path.append(Route.mediaDetail(id: $0)) },
                                onOwnPage: { kind in
                                    if !path.isEmpty { path.removeLast() }
                                    path.append(Route.forMedia(id, kind))
                                }
                            )
                        case let .episodeDetail(mediaId, episodeId):
                            EpisodeDetailView(
                                mediaId: mediaId,
                                episodeId: episodeId,
                                onPlay: { mediaFileId, epId, startAt in
                                    path.append(Route.player(mediaFileId: mediaFileId, mediaId: mediaId,
                                                              episodeId: epId, startAt: startAt))
                                },
                                onSelectEpisode: { path.append(Route.episodeDetail(mediaId: mediaId, episodeId: $0)) },
                                onSelectMedia: { path.append(Route.mediaDetail(id: $0)) }
                            )
                        case let .album(id):
                            AlbumView(mediaId: id, onSelectArtist: { path.append(Route.artist(id: $0)) })
                        case let .artist(id):
                            ArtistView(personId: id, onSelectAlbum: { path.append(Route.album(id: $0)) })
                        case let .podcast(id):
                            PodcastView(mediaId: id, onPlaying: { path.append(Route.nowPlaying) })
                        case let .audiobook(id):
                            AudiobookView(mediaId: id, onPlaying: { path.append(Route.nowPlaying) })
                        case .nowPlaying:
                            NowPlayingView(onClose: { if !path.isEmpty { path.removeLast() } },
                                           onSelectSpoken: { path.append(Route.forMedia($0, $1)) },
                                           onSelectAlbum: { path.append(Route.album(id: $0)) },
                                           onSelectArtist: { path.append(Route.artist(id: $0)) })
                        case let .player(mediaFileId, mediaId, episodeId, startAt, startPaused, launch, handover):
                            PlayerView(
                                mediaFileId: mediaFileId, mediaId: mediaId, episodeId: episodeId, startAt: startAt,
                                startPaused: startPaused, launch: launch, handover: handover,
                                onExit: { if !path.isEmpty { path.removeLast() } }
                            )
                            .id(playerReplacements)
                            .onAppear { MusicPlayer.shared.stop() }
                        case .search:
                            SearchView(onSelectMedia: { path.append(Route.forMedia($0, $1)) },
                                       onSelectArtist: { path.append(Route.artist(id: $0)) })
                        case .playlists:
                            PlaylistsView(onSelectPlaylist: { path.append(Route.playlistDetail(id: $0)) })
                        case let .playlistDetail(id):
                            PlaylistDetailView(playlistId: id, onPlay: { mediaFileId, mediaId, episodeId, startAt in
                                path.append(Route.player(mediaFileId: mediaFileId, mediaId: mediaId,
                                                          episodeId: episodeId, startAt: startAt))
                            })
                        case .partyLobby:
                            PartyLobbyView()
                        case let .partyDetail(id):
                            PartyDetailView(partyId: id)
                        case .settings:
                            SettingsView()
                        case .liveTv:
                            LiveTvView(
                                onWatch: { path.append(Route.livePlayer(channelId: $0)) },
                                onPlay: { mediaFileId, mediaId, episodeId in
                                    path.append(Route.player(mediaFileId: mediaFileId, mediaId: mediaId,
                                                              episodeId: episodeId, startAt: nil))
                                },
                                onOpen: { path.append(Route.mediaDetail(id: $0)) }
                            )
                        case let .livePlayer(channelId):
                            LivePlayerView(channelId: channelId, onExit: { if !path.isEmpty { path.removeLast() } })
                                .onAppear { MusicPlayer.shared.stop() }
                        default:
                            EmptyView() // onboarding routes never belong in the signed-in stack
                        }
                        }
                    }
                }
                .padding(.leading, railShown ? NavRail.contentInset : 0)
                // The ambient backdrop fills the screen behind the rail; only the pages are inset.
                .backgroundPreferenceValue(HeroScrollKey.self) {
                    BackdropView(backdrop: backdrop, heroScrolls: $0).ignoresSafeArea()
                }
                .focusSection()
                .overlay {
                    // The open rail dims the page; the page never reflows under it.
                    Color.black.opacity(railFocus == nil ? 0 : 0.35).ignoresSafeArea().allowsHitTesting(false)
                }
                if railShown {
                    NavRail(path: $path, focus: $railFocus,
                            onPage: { Task { await handFocusToPage(after: .milliseconds(500)) } },
                            onQueue: { queueFromRail = true; queueOpen = true })
                        .disabled(!railEnabled)
                        // The open rail covers the page's left edge, so Right never finds it on its own.
                        .onMoveCommand { if $0 == .right { leaveRail() } }
                        // Back from an open rail returns to the page, except on Home where it leaves the app.
                        .onExitCommand(perform: path.isEmpty ? nil : leaveRail)
                }
            }
            .focusScope(shell)
            .animation(.easeOut(duration: 0.2), value: railFocus == nil)
            .task { await handFocusToPage() }
        } else {
            NavigationStack(path: $path) {
                SelectUserView(path: $path)
                    .navigationDestination(for: Route.self) { route in
                        switch route {
                        case let .quickConnect(userId, username):
                            QuickConnectView(userId: userId, username: username)
                        case let .login(username):
                            LoginView(prefilledUsername: username)
                        default:
                            EmptyView() // main-shell routes are unreachable while signed out
                        }
                    }
            }
        }
    }
}
