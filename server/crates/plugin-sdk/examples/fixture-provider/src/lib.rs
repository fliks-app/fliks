//! Test fixture: a metadata provider answering canned records.

use fliks_plugin_sdk::bindings::wasi::http::types::Method;
use fliks_plugin_sdk::{ExternalId, HttpRequest, HttpResponse, Plugin, host, http, json_response};
use fliks_plugin_sdk_provider::{
    ArtistRef, ImageCandidate, ImageScope, Lang, MetadataProvider, ProviderError, SearchQuery,
    TrackRef, UpstreamError, export_provider, images_json,
};
use serde_json::json;

struct Fixture;

/// A 2x3 RGB PNG, the image every `plugin:poster...` reference names.
const POSTER: [u8; 73] = [
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0x02, 0x00, 0x00, 0x00, 0x03, 0x08, 0x02, 0x00, 0x00, 0x00, 0x36, 0x88, 0x49,
    0xd6, 0x00, 0x00, 0x00, 0x10, 0x49, 0x44, 0x41, 0x54, 0x78, 0x9c, 0x63, 0x38, 0x91, 0x62, 0x04,
    0x44, 0x0c, 0x28, 0x14, 0x00, 0x59, 0xbb, 0x08, 0x35, 0xe3, 0x1b, 0x7a, 0xa4, 0x00, 0x00, 0x00,
    0x00, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

impl Plugin for Fixture {
    /// `/fetch?url=` gets the url, to test the pacing of route calls; anything else answers the
    /// plugin's own config keys, to test what `config-get` lets a provider read.
    fn http(req: HttpRequest) -> Result<HttpResponse, String> {
        if req.path.ends_with("/fetch") {
            let url = req
                .query
                .iter()
                .find(|(k, _)| k == "url")
                .map(|(_, v)| v.clone());
            let r = http::Request::new(Method::Get, url.unwrap_or_default()).send();
            let body = match r {
                Ok(r) => json!({ "status": r.status }),
                Err(e) => json!({ "error": format!("{e:?}") }),
            };
            return Ok(json_response(200, body.to_string()));
        }
        let body = match host::config_get(None) {
            Ok(v) => json!(v.into_iter().collect::<std::collections::BTreeMap<_, _>>()),
            Err(e) => json!({ "error": e.code }),
        };
        Ok(json_response(200, body.to_string()))
    }
}

impl MetadataProvider for Fixture {
    fn search(q: SearchQuery, _lang: Lang) -> Result<String, ProviderError> {
        if q.query == "scalars" {
            return Ok("[1]".into());
        }
        Ok(json!([{ "title": q.query, "ids": { "org.example.anime:aid": "1" } }]).to_string())
    }
    fn fetch_work(_kind: String, id: ExternalId, lang: Lang) -> Result<String, ProviderError> {
        match id.value.as_str() {
            "1" => Ok(json!({ "title": "Sample", "language": lang.locale,
                "posterUrl": "plugin:poster/1" })
            .to_string()),
            "coll" | "slow-coll" => Ok(json!({
                "title": "Sample",
                "collection": [{ "name": "Sample Saga", "namespace": "org.example.anime:aid", "id": "7", "position": 2 }],
                "tmdbCollectionId": 9, "tmdbCollectionName": "Foreign"
            })
            .to_string()),
            "not-json" => Ok("{".into()),
            "array" => Ok("[]".into()),
            "huge" => {
                let mut s = String::with_capacity((16 << 20) + 16);
                s.push_str(r#"{"title":""#);
                s.extend(std::iter::repeat_n('x', 16 << 20));
                s.push_str(r#""}"#);
                Ok(s)
            }
            "unauthorized" => Err(ProviderError::Unauthorized),
            "slow" => {
                std::thread::sleep(std::time::Duration::from_millis(800));
                Ok(json!({ "title": "slow" }).to_string())
            }
            "slow-unauthorized" => {
                std::thread::sleep(std::time::Duration::from_millis(800));
                Err(ProviderError::Unauthorized)
            }
            "unsupported" => Err(ProviderError::Unsupported),
            "limited" => Err(ProviderError::RateLimited(Some(7))),
            "upstream" => Err(ProviderError::Upstream(UpstreamError {
                status: Some(503),
                message: "maintenance".into(),
            })),
            "transport" => {
                let _ = http::Request::new(Method::Get, "http://127.0.0.1:1/").send();
                Err(ProviderError::Upstream(UpstreamError {
                    status: None,
                    message: "connection refused".into(),
                }))
            }
            v if v.starts_with("body-") => {
                let url = format!("http://127.0.0.1:{}/", &v[5..]);
                let _ = http::Request::new(Method::Get, &url).send();
                Err(ProviderError::Upstream(UpstreamError {
                    status: None,
                    message: "body cut".into(),
                }))
            }
            "limits" => Err(ProviderError::Upstream(UpstreamError {
                status: None,
                message: host::provider_set_limits(1.0, 1, Some(5))
                    .err()
                    .map_or_else(|| "accepted".into(), |e| e.code),
            })),
            "invalid" => Err(ProviderError::Upstream(UpstreamError {
                status: None,
                message: "no title".into(),
            })),
            "trap" => panic!("fixture trap"),
            _ => Err(ProviderError::NotFound),
        }
    }
    fn fetch_children(
        _kind: String,
        id: ExternalId,
        season: Option<u32>,
        _lang: Lang,
    ) -> Result<String, ProviderError> {
        if id.value == "slow-coll" {
            std::thread::sleep(std::time::Duration::from_millis(1500));
        }
        Ok(json!([{ "seasonNumber": season.unwrap_or(1), "episodes": [] }]).to_string())
    }
    fn list(
        kind: String,
        name: String,
        params: Vec<(String, String)>,
        lang: Lang,
    ) -> Result<String, ProviderError> {
        let got = |k: &str| {
            params
                .iter()
                .find(|(n, _)| n == k)
                .map_or("", |(_, v)| v.as_str())
        };
        match name.as_str() {
            "trending" => Ok(
                json!([{ "title": format!("{kind}:{}:{}", got("window"), lang.locale) }])
                    .to_string(),
            ),
            "discover" => Ok(json!([{ "title": format!("{params:?}") }]).to_string()),
            "genres" => Ok(json!([{ "id": 1, "name": "Action" }]).to_string()),
            "popular" => Ok("[1]".into()),
            "upcoming" => Ok("{}".into()),
            _ => Err(ProviderError::Unsupported),
        }
    }
    fn fetch_images(
        _kind: String,
        _id: ExternalId,
        _scope: ImageScope,
        _lang: Lang,
    ) -> Result<String, ProviderError> {
        let c = |url: &str| ImageCandidate {
            url: url.into(),
            slot: "poster".into(),
            ..ImageCandidate::default()
        };
        Ok(images_json(&[
            c("plugin:poster/2"),
            c("https://cdn.example.org/p.jpg"),
            c("https://img.cdn.example.org/p.jpg"),
        ]))
    }
    fn fetch_image(reference: String) -> Result<Vec<u8>, ProviderError> {
        if reference.starts_with("poster/") {
            Ok(POSTER.to_vec())
        } else {
            Err(ProviderError::NotFound)
        }
    }
    fn recording_releases(recording: ExternalId) -> Result<Vec<ExternalId>, ProviderError> {
        let id = |provider: &str, value: &str| ExternalId {
            provider: provider.into(),
            value: value.into(),
        };
        const A: &str = "9bd4a9bd-0000-4000-8000-000000000001";
        match recording.value.as_str() {
            "good" => Ok(vec![id("tmdb", A), id("tmdb", &A.to_uppercase())]),
            "not-uuid" => Ok(vec![id("tmdb", "9bd4a9bd")]),
            "foreign" => Ok(vec![id("other", A)]),
            _ => Err(ProviderError::NotFound),
        }
    }
    fn find_by(
        source: ExternalId,
        _lang: Lang,
    ) -> Result<Option<(ExternalId, String)>, ProviderError> {
        Ok(matches!(source.value.as_str(), "tt1" | "tt3").then(|| {
            let provider = if source.value == "tt1" {
                "tmdb"
            } else {
                "other"
            }
            .to_owned();
            (
                ExternalId {
                    provider,
                    value: "1".into(),
                },
                "series".into(),
            )
        }))
    }
    fn find_by_kind(
        kind: String,
        source: ExternalId,
        lang: Lang,
    ) -> Result<Option<ExternalId>, ProviderError> {
        if source.value != "tt4" {
            return Ok(Self::find_by(source, lang)?.map(|(id, _)| id));
        }
        let value = if kind == "movie" { "4" } else { "5" };
        Ok(Some(ExternalId {
            provider: "tmdb".into(),
            value: value.into(),
        }))
    }
    fn top_tracks(artist: ArtistRef, limit: u32) -> Result<String, ProviderError> {
        let list = json!([
            { "title": "Fixture Hit", "recordingId": "11111111-1111-4111-8111-111111111111",
              "listenCount": 42, "durationMs": 200000, "albumTitle": "Fixture Album" },
            { "title": "Second Song", "externalId": "fx-2" }
        ]);
        discovery(&artist, limit, list)
    }
    fn similar_artists(artist: ArtistRef, limit: u32) -> Result<String, ProviderError> {
        let list = json!([
            { "name": "Fixture Neighbour", "mbid": "22222222-2222-4222-8222-222222222222",
              "score": 0.9 },
            { "name": "Other Neighbour", "externalId": "fx-n2", "imageUrl": null }
        ]);
        discovery(&artist, limit, list)
    }
    fn track_popularity(tracks: Vec<TrackRef>) -> Result<Vec<Option<f32>>, ProviderError> {
        Ok(tracks
            .iter()
            .map(|t| (t.title == "Fixture Hit").then_some(80.0))
            .collect())
    }
    fn trending(_target: String, _lang: Lang) -> Result<String, ProviderError> {
        Ok(
            json!([{ "hitType": "album", "provider": "org.example.anime:aid",
            "externalId": "fx-trend", "title": "Fixture Trend" }])
            .to_string(),
        )
    }
}

/// The canned `list` cut to `limit`; the artists "Unavailable Artist" and "Empty Artist" fail and answer nothing.
fn discovery(
    artist: &ArtistRef,
    limit: u32,
    list: serde_json::Value,
) -> Result<String, ProviderError> {
    match artist.name.as_str() {
        "Unavailable Artist" => Err(ProviderError::Upstream(UpstreamError {
            status: Some(503),
            message: "maintenance".into(),
        })),
        "Empty Artist" => Ok("[]".into()),
        _ => Ok(json!(
            list.as_array()
                .unwrap()
                .iter()
                .take(limit as usize)
                .collect::<Vec<_>>()
        )
        .to_string()),
    }
}

export_provider!(Fixture);
