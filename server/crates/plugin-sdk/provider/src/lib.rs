//! Provider plugins: the `full-provider` world, which adds `metadata-provider`, `scene`, `lyrics-provider`,
//! `image-provider`, `image-source`, `kind-finder` and `music-discovery` to the `plugin` world (a provider without those capabilities is also a valid `provider` world).
//! Its imports are those of `fliks_plugin_sdk::bindings`; only the new exports are generated here.

pub mod bindings {
    wit_bindgen::generate!({
        path: "../wit",
        world: "full-provider",
        generate_all,
        pub_export_macro: true,
        export_macro_name: "__export_provider_world",
        default_bindings_module: "fliks_plugin_sdk_provider::bindings",
        with: {
            "fliks:plugin/types@3.0.0": fliks_plugin_sdk::bindings::fliks::plugin::types,
            "fliks:plugin/host@3.0.0": fliks_plugin_sdk::bindings::fliks::plugin::host,
            "fliks:plugin/db@3.0.0": fliks_plugin_sdk::bindings::fliks::plugin::db,
            "fliks:plugin/log@3.0.0": fliks_plugin_sdk::bindings::fliks::plugin::log,
            "fliks:plugin/notify@3.0.0": fliks_plugin_sdk::bindings::fliks::plugin::notify,
            "fliks:plugin/watched@3.0.0": fliks_plugin_sdk::bindings::fliks::plugin::watched,
            "wasi:cli/environment@0.2.12": wasip2::cli::environment,
            "wasi:cli/exit@0.2.12": wasip2::cli::exit,
            "wasi:cli/stdin@0.2.12": wasip2::cli::stdin,
            "wasi:cli/stdout@0.2.12": wasip2::cli::stdout,
            "wasi:cli/stderr@0.2.12": wasip2::cli::stderr,
            "wasi:cli/terminal-input@0.2.12": wasip2::cli::terminal_input,
            "wasi:cli/terminal-output@0.2.12": wasip2::cli::terminal_output,
            "wasi:cli/terminal-stdin@0.2.12": wasip2::cli::terminal_stdin,
            "wasi:cli/terminal-stdout@0.2.12": wasip2::cli::terminal_stdout,
            "wasi:cli/terminal-stderr@0.2.12": wasip2::cli::terminal_stderr,
            "wasi:clocks/monotonic-clock@0.2.12": wasip2::clocks::monotonic_clock,
            "wasi:clocks/wall-clock@0.2.12": wasip2::clocks::wall_clock,
            "wasi:filesystem/types@0.2.12": wasip2::filesystem::types,
            "wasi:filesystem/preopens@0.2.12": wasip2::filesystem::preopens,
            "wasi:http/types@0.2.12": wasip2::http::types,
            "wasi:http/outgoing-handler@0.2.12": wasip2::http::outgoing_handler,
            "wasi:io/error@0.2.12": wasip2::io::error,
            "wasi:io/poll@0.2.12": wasip2::io::poll,
            "wasi:io/streams@0.2.12": wasip2::io::streams,
            "wasi:random/insecure-seed@0.2.12": wasip2::random::insecure_seed,
            "wasi:random/insecure@0.2.12": wasip2::random::insecure,
            "wasi:random/random@0.2.12": wasip2::random::random,
            "wasi:sockets/network@0.2.12": wasip2::sockets::network,
            "wasi:sockets/instance-network@0.2.12": wasip2::sockets::instance_network,
            "wasi:sockets/ip-name-lookup@0.2.12": wasip2::sockets::ip_name_lookup,
            "wasi:sockets/tcp@0.2.12": wasip2::sockets::tcp,
            "wasi:sockets/tcp-create-socket@0.2.12": wasip2::sockets::tcp_create_socket,
            "wasi:sockets/udp@0.2.12": wasip2::sockets::udp,
            "wasi:sockets/udp-create-socket@0.2.12": wasip2::sockets::udp_create_socket,
        },
    });
}

pub use bindings::exports::fliks::plugin::image_provider::ImageScope;
pub use bindings::exports::fliks::plugin::lyrics_provider::{LyricsHit, LyricsQuery};
pub use bindings::exports::fliks::plugin::metadata_provider::{
    Lang, ProviderError, SearchQuery, UpstreamError,
};
pub use bindings::exports::fliks::plugin::music_discovery::{ArtistRef, TrackRef};
pub use bindings::exports::fliks::plugin::scene::ScenePair;
#[doc(hidden)]
pub use fliks_plugin_sdk as sdk;

/// One entry of the list `fetch_images` answers; `slot` is `poster`, `fanart`, `logo`, `still`, `cover` or `photo`.
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct ImageCandidate {
    pub url: String,
    pub slot: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub language: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub width: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub height: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub score: Option<f64>,
}

/// The json `fetch_images` answers for a list of candidates.
pub fn images_json(list: &[ImageCandidate]) -> String {
    serde_json::to_string(list).expect("candidates serialize")
}

/// The `metadata-provider` export, one method per function. A record is a JSON document in the
/// shape of the metadata specs; the host only calls what the manifest's `provider.kinds` declares.
pub trait MetadataProvider {
    fn search(_q: SearchQuery, _lang: Lang) -> Result<String, ProviderError> {
        Err(ProviderError::Unsupported)
    }
    fn fetch_work(
        _kind: String,
        _id: fliks_plugin_sdk::ExternalId,
        _lang: Lang,
    ) -> Result<String, ProviderError> {
        Err(ProviderError::Unsupported)
    }
    fn fetch_children(
        _kind: String,
        _id: fliks_plugin_sdk::ExternalId,
        _season: Option<u32>,
        _lang: Lang,
    ) -> Result<String, ProviderError> {
        Err(ProviderError::Unsupported)
    }
    fn child_stubs(
        _kind: String,
        _id: fliks_plugin_sdk::ExternalId,
        _lang: Lang,
    ) -> Result<String, ProviderError> {
        Err(ProviderError::Unsupported)
    }
    /// The id and kind this provider knows the work of `source` by.
    fn find_by(
        _source: fliks_plugin_sdk::ExternalId,
        _lang: Lang,
    ) -> Result<Option<(fliks_plugin_sdk::ExternalId, String)>, ProviderError> {
        Err(ProviderError::Unsupported)
    }
    fn fetch_edition(
        _edition: fliks_plugin_sdk::ExternalId,
        _lang: Lang,
    ) -> Result<Option<String>, ProviderError> {
        Err(ProviderError::Unsupported)
    }
    /// The releases holding a recording (a `musicbrainz` or `isrc` id).
    fn recording_releases(
        _recording: fliks_plugin_sdk::ExternalId,
    ) -> Result<Vec<fliks_plugin_sdk::ExternalId>, ProviderError> {
        Err(ProviderError::Unsupported)
    }
    fn fetch_chapters(
        _edition: fliks_plugin_sdk::ExternalId,
        _lang: Lang,
    ) -> Result<Option<String>, ProviderError> {
        Err(ProviderError::Unsupported)
    }
    fn fetch_person(
        _id: fliks_plugin_sdk::ExternalId,
        _lang: Lang,
    ) -> Result<String, ProviderError> {
        Err(ProviderError::Unsupported)
    }
    fn person_credits(
        _id: fliks_plugin_sdk::ExternalId,
        _lang: Lang,
    ) -> Result<String, ProviderError> {
        Err(ProviderError::Unsupported)
    }
    fn list(
        _kind: String,
        _name: String,
        _params: Vec<(String, String)>,
        _lang: Lang,
    ) -> Result<String, ProviderError> {
        Err(ProviderError::Unsupported)
    }
    /// The ids of `origin` this provider has a scene mapping for.
    fn scene_mapped_ids(_origin: String) -> Result<Vec<String>, ProviderError> {
        Err(ProviderError::Unsupported)
    }
    /// The scene to aired numbering of one id; none when it has no mapping.
    fn scene_mapping(
        _id: fliks_plugin_sdk::ExternalId,
    ) -> Result<Option<Vec<ScenePair>>, ProviderError> {
        Err(ProviderError::Unsupported)
    }
    /// The lyrics of a track; none is a miss. Called only for a manifest that declares `lyrics` under `album`.
    fn fetch_lyrics(_q: LyricsQuery) -> Result<Option<LyricsHit>, ProviderError> {
        Err(ProviderError::Unsupported)
    }
    /// The image candidates of `scope` as the json of [`images_json`]. Called only for a manifest that declares
    /// `images` under the kind.
    fn fetch_images(
        _kind: String,
        _id: fliks_plugin_sdk::ExternalId,
        _scope: ImageScope,
        _lang: Lang,
    ) -> Result<String, ProviderError> {
        Err(ProviderError::Unsupported)
    }
    /// The bytes of an image this provider named `plugin:<reference>` in a record or a candidate. Called only for a
    /// manifest that declares `imageBytes` under some kind.
    fn fetch_image(_reference: String) -> Result<Vec<u8>, ProviderError> {
        Err(ProviderError::Unsupported)
    }
    /// The id this provider knows the work of `kind` that `source` names by, none when it knows no work of that
    /// kind for it. Called only for a manifest that declares `findByKind` under `kind`.
    fn find_by_kind(
        _kind: String,
        _source: fliks_plugin_sdk::ExternalId,
        _lang: Lang,
    ) -> Result<Option<fliks_plugin_sdk::ExternalId>, ProviderError> {
        Err(ProviderError::Unsupported)
    }
    /// A json list of the artist's best tracks, at most `limit`. Called only for a manifest that declares `topTracks`
    /// under `album`.
    fn top_tracks(_artist: ArtistRef, _limit: u32) -> Result<String, ProviderError> {
        Err(ProviderError::Unsupported)
    }
    /// A json list of artists close to `artist`, at most `limit`. Called only for a manifest that declares
    /// `similarArtists` under `album`.
    fn similar_artists(_artist: ArtistRef, _limit: u32) -> Result<String, ProviderError> {
        Err(ProviderError::Unsupported)
    }
    /// One popularity (0 to 100) per track, in order, none when unknown. Called only for a manifest that declares
    /// `trackPopularity` under `album`.
    fn track_popularity(_tracks: Vec<TrackRef>) -> Result<Vec<Option<f32>>, ProviderError> {
        Err(ProviderError::Unsupported)
    }
    /// A json list of search records trending for `target`. Called only for a manifest that declares `trending`
    /// under `album`.
    fn trending(_target: String, _lang: Lang) -> Result<String, ProviderError> {
        Err(ProviderError::Unsupported)
    }
}

/// Exports a type that is both a [`Plugin`](fliks_plugin_sdk::Plugin) and a [`MetadataProvider`].
#[macro_export]
macro_rules! export_provider {
    ($t:ty) => {
        struct __FliksProvider;
        impl $crate::bindings::exports::fliks::plugin::guest::Guest for __FliksProvider {
            $crate::sdk::__guest_fns!($t);
        }
        impl $crate::bindings::exports::fliks::plugin::metadata_provider::Guest
            for __FliksProvider
        {
            fn search(
                q: $crate::SearchQuery,
                lang: $crate::Lang,
            ) -> Result<String, $crate::ProviderError> {
                <$t as $crate::MetadataProvider>::search(q, lang)
            }
            fn fetch_work(
                kind: String,
                id: $crate::sdk::ExternalId,
                lang: $crate::Lang,
            ) -> Result<String, $crate::ProviderError> {
                <$t as $crate::MetadataProvider>::fetch_work(kind, id, lang)
            }
            fn fetch_children(
                kind: String,
                id: $crate::sdk::ExternalId,
                season: Option<u32>,
                lang: $crate::Lang,
            ) -> Result<String, $crate::ProviderError> {
                <$t as $crate::MetadataProvider>::fetch_children(kind, id, season, lang)
            }
            fn child_stubs(
                kind: String,
                id: $crate::sdk::ExternalId,
                lang: $crate::Lang,
            ) -> Result<String, $crate::ProviderError> {
                <$t as $crate::MetadataProvider>::child_stubs(kind, id, lang)
            }
            fn find_by(
                source: $crate::sdk::ExternalId,
                lang: $crate::Lang,
            ) -> Result<Option<($crate::sdk::ExternalId, String)>, $crate::ProviderError> {
                <$t as $crate::MetadataProvider>::find_by(source, lang)
            }
            fn fetch_edition(
                edition: $crate::sdk::ExternalId,
                lang: $crate::Lang,
            ) -> Result<Option<String>, $crate::ProviderError> {
                <$t as $crate::MetadataProvider>::fetch_edition(edition, lang)
            }
            fn recording_releases(
                recording: $crate::sdk::ExternalId,
            ) -> Result<Vec<$crate::sdk::ExternalId>, $crate::ProviderError> {
                <$t as $crate::MetadataProvider>::recording_releases(recording)
            }
            fn fetch_chapters(
                edition: $crate::sdk::ExternalId,
                lang: $crate::Lang,
            ) -> Result<Option<String>, $crate::ProviderError> {
                <$t as $crate::MetadataProvider>::fetch_chapters(edition, lang)
            }
            fn fetch_person(
                id: $crate::sdk::ExternalId,
                lang: $crate::Lang,
            ) -> Result<String, $crate::ProviderError> {
                <$t as $crate::MetadataProvider>::fetch_person(id, lang)
            }
            fn person_credits(
                id: $crate::sdk::ExternalId,
                lang: $crate::Lang,
            ) -> Result<String, $crate::ProviderError> {
                <$t as $crate::MetadataProvider>::person_credits(id, lang)
            }
            fn list(
                kind: String,
                name: String,
                params: Vec<(String, String)>,
                lang: $crate::Lang,
            ) -> Result<String, $crate::ProviderError> {
                <$t as $crate::MetadataProvider>::list(kind, name, params, lang)
            }
        }
        impl $crate::bindings::exports::fliks::plugin::scene::Guest for __FliksProvider {
            fn scene_mapped_ids(origin: String) -> Result<Vec<String>, $crate::ProviderError> {
                <$t as $crate::MetadataProvider>::scene_mapped_ids(origin)
            }
            fn scene_mapping(
                id: $crate::sdk::ExternalId,
            ) -> Result<Option<Vec<$crate::ScenePair>>, $crate::ProviderError> {
                <$t as $crate::MetadataProvider>::scene_mapping(id)
            }
        }
        impl $crate::bindings::exports::fliks::plugin::lyrics_provider::Guest for __FliksProvider {
            fn fetch_lyrics(
                q: $crate::LyricsQuery,
            ) -> Result<Option<$crate::LyricsHit>, $crate::ProviderError> {
                <$t as $crate::MetadataProvider>::fetch_lyrics(q)
            }
        }
        impl $crate::bindings::exports::fliks::plugin::image_provider::Guest for __FliksProvider {
            fn fetch_images(
                kind: String,
                id: $crate::sdk::ExternalId,
                scope: $crate::ImageScope,
                lang: $crate::Lang,
            ) -> Result<String, $crate::ProviderError> {
                <$t as $crate::MetadataProvider>::fetch_images(kind, id, scope, lang)
            }
        }
        impl $crate::bindings::exports::fliks::plugin::image_source::Guest for __FliksProvider {
            fn fetch_image(reference: String) -> Result<Vec<u8>, $crate::ProviderError> {
                <$t as $crate::MetadataProvider>::fetch_image(reference)
            }
        }
        impl $crate::bindings::exports::fliks::plugin::kind_finder::Guest for __FliksProvider {
            fn find_by_kind(
                kind: String,
                source: $crate::sdk::ExternalId,
                lang: $crate::Lang,
            ) -> Result<Option<$crate::sdk::ExternalId>, $crate::ProviderError> {
                <$t as $crate::MetadataProvider>::find_by_kind(kind, source, lang)
            }
        }
        impl $crate::bindings::exports::fliks::plugin::music_discovery::Guest for __FliksProvider {
            fn top_tracks(
                artist: $crate::ArtistRef,
                limit: u32,
            ) -> Result<String, $crate::ProviderError> {
                <$t as $crate::MetadataProvider>::top_tracks(artist, limit)
            }
            fn similar_artists(
                artist: $crate::ArtistRef,
                limit: u32,
            ) -> Result<String, $crate::ProviderError> {
                <$t as $crate::MetadataProvider>::similar_artists(artist, limit)
            }
            fn track_popularity(
                tracks: Vec<$crate::TrackRef>,
            ) -> Result<Vec<Option<f32>>, $crate::ProviderError> {
                <$t as $crate::MetadataProvider>::track_popularity(tracks)
            }
            fn trending(
                target: String,
                lang: $crate::Lang,
            ) -> Result<String, $crate::ProviderError> {
                <$t as $crate::MetadataProvider>::trending(target, lang)
            }
        }
        // Native builds (unit tests, clippy) cannot link the component export names.
        #[cfg(target_arch = "wasm32")]
        $crate::bindings::__export_provider_world!(
            __FliksProvider with_types_in $crate::bindings
        );
        // Natively the exports stay reachable, so the plugin's code is not dead.
        #[cfg(not(target_arch = "wasm32"))]
        const _: () = {
            use $crate::bindings::exports::fliks::plugin::guest::Guest as G;
            use $crate::bindings::exports::fliks::plugin::metadata_provider::Guest as P;
            use $crate::bindings::exports::fliks::plugin::image_provider::Guest as I;
            use $crate::bindings::exports::fliks::plugin::image_source::Guest as B;
            use $crate::bindings::exports::fliks::plugin::kind_finder::Guest as K;
            use $crate::bindings::exports::fliks::plugin::lyrics_provider::Guest as L;
            use $crate::bindings::exports::fliks::plugin::music_discovery::Guest as D;
            use $crate::bindings::exports::fliks::plugin::scene::Guest as S;
            let _ = (
                <__FliksProvider as G>::hello,
                <__FliksProvider as G>::health,
                <__FliksProvider as G>::start,
                <__FliksProvider as G>::job,
                <__FliksProvider as G>::scheduled,
                <__FliksProvider as G>::http,
                <__FliksProvider as G>::event,
                <__FliksProvider as G>::config_changed,
                <__FliksProvider as G>::shutdown,
                <__FliksProvider as P>::search,
                <__FliksProvider as P>::fetch_work,
                <__FliksProvider as P>::fetch_children,
                <__FliksProvider as P>::child_stubs,
                <__FliksProvider as P>::find_by,
                <__FliksProvider as P>::fetch_edition,
                <__FliksProvider as P>::recording_releases,
                <__FliksProvider as P>::fetch_chapters,
                <__FliksProvider as P>::fetch_person,
                <__FliksProvider as P>::person_credits,
                <__FliksProvider as P>::list,
                <__FliksProvider as S>::scene_mapped_ids,
                <__FliksProvider as S>::scene_mapping,
                <__FliksProvider as L>::fetch_lyrics,
                <__FliksProvider as I>::fetch_images,
                <__FliksProvider as B>::fetch_image,
                <__FliksProvider as K>::find_by_kind,
                <__FliksProvider as D>::top_tracks,
                <__FliksProvider as D>::similar_artists,
                <__FliksProvider as D>::track_popularity,
                <__FliksProvider as D>::trending,
            );
        };
    };
}
