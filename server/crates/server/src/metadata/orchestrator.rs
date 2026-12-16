//! The snapshot cache and single-flight in front of the providers (`metadata-orchestrator.md` rules 29-33).
use super::{Credits, EditionRef, MetaError, Metadata, PersonDetails, Upstream};
use crate::sync::MutexExt;
use fliks_domain::{
    external_id::Namespace,
    media::kind::MediaKind,
    metadata::{language::Resolved, limiter::Priority},
};
use futures_util::{
    FutureExt,
    future::{BoxFuture, Shared},
};
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};

/// The artist credits snapshot: the discography.
const ARTIST_CREDITS: &str = "credits-2";

/// What one provider answer is stored and shared under.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Key {
    pub provider: Namespace,
    pub resource: &'static str,
    pub kind: MediaKind,
    pub id: String,
    pub language: String,
}

type Call = BoxFuture<'static, Result<Value, Upstream>>;
type FlightKey = (Key, Priority);
pub(super) type Flights = Arc<Mutex<HashMap<FlightKey, Shared<Call>>>>;

/// Takes a flight out of the map when its task ends, by completion or by a panic.
struct Release {
    flights: Flights,
    key: FlightKey,
}

impl Drop for Release {
    fn drop(&mut self) {
        let mut flights = self.flights.lock_clean();
        flights.remove(&self.key);
    }
}

impl Metadata {
    fn key(
        &self,
        p: Namespace,
        resource: &'static str,
        kind: MediaKind,
        id: &str,
        lang: &Resolved,
    ) -> Key {
        Key {
            provider: p,
            resource,
            kind,
            id: id.to_owned(),
            language: lang.tmdb_locale.clone(),
        }
    }

    /// The work record of `id`, from its snapshot or the provider.
    pub async fn work(
        &self,
        p: Namespace,
        kind: MediaKind,
        id: &str,
        lang: &Resolved,
        prio: Priority,
    ) -> Result<Value, MetaError> {
        let provider = self.of(p);
        let ttl = provider.snapshot_ttl("work");
        let (id_owned, lang_owned) = (id.to_owned(), lang.clone());
        let call = move || {
            async move {
                provider
                    .fetch_work(kind, &id_owned, &lang_owned, prio)
                    .await
            }
            .boxed()
        };
        self.snapshot(self.key(p, "work", kind, id, lang), prio, ttl, call)
            .await
    }

    /// The work record of `id` when its snapshot is stored and fresh; never calls the provider.
    pub async fn peek_work(
        &self,
        p: Namespace,
        kind: MediaKind,
        id: &str,
        lang: &Resolved,
    ) -> Option<Value> {
        self.cached(&self.key(p, "work", kind, id, lang))
            .await
            .ok()
            .flatten()
    }

    /// The children of `id` (the seasons of a series, the editions of a book), from its snapshot or the provider.
    /// `season` asks for that season alone; its snapshot key is apart from the whole series'.
    pub async fn children(
        &self,
        p: Namespace,
        kind: MediaKind,
        id: &str,
        season: Option<u32>,
        lang: &Resolved,
        prio: Priority,
    ) -> Result<Vec<Value>, MetaError> {
        let provider = self.of(p);
        let ttl = provider.snapshot_ttl("children");
        let (id_owned, lang_owned) = (id.to_owned(), lang.clone());
        let call = move || {
            async move {
                let all = provider
                    .fetch_children(kind, &id_owned, season, &lang_owned, prio)
                    .await?;
                Ok(Value::Array(all))
            }
            .boxed()
        };
        let mut key = self.key(p, "children", kind, id, lang);
        if let Some(n) = season {
            key.id = format!("{id}/s{n}");
        }
        match self.snapshot(key, prio, ttl, call).await? {
            Value::Array(all) => Ok(all),
            _ => Ok(vec![]),
        }
    }

    /// The edition `e` names as `p` records it, from its snapshot or the provider; `None` when `p` cannot
    /// look the namespace up. A foreign namespace is keyed `<namespace>:<value>` (`book-metadata.md` rule 6).
    pub async fn edition(
        &self,
        p: Namespace,
        e: (Namespace, &str),
        lang: &Resolved,
        prio: Priority,
    ) -> Result<Option<Value>, MetaError> {
        let provider = self.of(p);
        let ttl = provider.snapshot_ttl("edition");
        let (namespace, value) = (e.0, e.1.to_owned());
        let id = if namespace == p {
            value.clone()
        } else {
            format!("{namespace}:{value}")
        };
        let lang_owned = lang.clone();
        let call = move || {
            async move {
                let e = EditionRef {
                    namespace,
                    value: &value,
                };
                let found = provider.fetch_edition(&e, &lang_owned, prio).await?;
                Ok(found.unwrap_or(Value::Null))
            }
            .boxed()
        };
        let key = self.key(p, "edition", MediaKind::Book, &id, lang);
        Ok(match self.snapshot(key, prio, ttl, call).await? {
            Value::Null => None,
            v => Some(v),
        })
    }

    /// The releases of `p` holding the recording `id` of `source`, from its snapshot or the provider.
    pub async fn recording_releases(
        &self,
        p: Namespace,
        source: Namespace,
        id: &str,
        lang: &Resolved,
        prio: Priority,
    ) -> Result<Vec<String>, MetaError> {
        let provider = self.of(p);
        let ttl = provider.snapshot_ttl("recording");
        let id_owned = id.to_owned();
        let call = move || {
            async move {
                let all = provider.recording_releases(source, &id_owned, prio).await?;
                Ok(Value::Array(all.into_iter().map(Value::String).collect()))
            }
            .boxed()
        };
        let key_id = if source == p {
            id.to_owned()
        } else {
            format!("{source}:{id}")
        };
        let key = self.key(p, "recording", MediaKind::Album, &key_id, lang);
        Ok(match self.snapshot(key, prio, ttl, call).await? {
            Value::Array(all) => all
                .into_iter()
                .filter_map(|v| v.as_str().map(str::to_owned))
                .collect(),
            _ => vec![],
        })
    }

    /// The discography of the artist `id` as `p` lists it, from its snapshot or the provider.
    pub async fn albums(
        &self,
        p: Namespace,
        id: &str,
        lang: &Resolved,
        prio: Priority,
    ) -> Result<Vec<Value>, MetaError> {
        Ok(self.artist_credits(p, id, lang, prio).await?.albums)
    }

    /// The discography of the artist `id` as `p` lists it, from its snapshot or the provider.
    pub async fn artist_credits(
        &self,
        p: Namespace,
        id: &str,
        lang: &Resolved,
        prio: Priority,
    ) -> Result<Credits, MetaError> {
        let provider = self.of(p);
        let ttl = provider.snapshot_ttl("credits");
        let (id_owned, lang_owned) = (id.to_owned(), lang.clone());
        let call = move || {
            async move {
                let c = provider
                    .person_credits(&id_owned, &lang_owned, prio)
                    .await?;
                Ok(serde_json::json!({"albums": c.albums}))
            }
            .boxed()
        };
        let body = self
            .snapshot(
                self.key(p, ARTIST_CREDITS, MediaKind::Album, id, lang),
                prio,
                ttl,
                call,
            )
            .await?;
        Ok(Credits {
            albums: body["albums"].as_array().cloned().unwrap_or_default(),
            ..Credits::default()
        })
    }

    /// What the discovery provider `p` answers for the artist `mbid` under `resource` (`top-tracks`, `similar`),
    /// from its snapshot or `fetch`; stored for `snapshotTtlSecs.discovery`.
    pub async fn discovery<T>(
        &self,
        p: Namespace,
        resource: &'static str,
        mbid: &str,
        prio: Priority,
        fetch: impl FnOnce() -> BoxFuture<'static, Result<T, Upstream>>,
    ) -> Result<T, MetaError>
    where
        T: serde::Serialize + serde::de::DeserializeOwned + Send + 'static,
    {
        let ttl = self.of(p).snapshot_ttl("discovery");
        let key = Key {
            provider: p,
            resource,
            kind: MediaKind::Album,
            id: mbid.to_owned(),
            language: String::new(),
        };
        let call = move || {
            let call = fetch();
            async move { Ok(serde_json::to_value(call.await?).unwrap_or_default()) }.boxed()
        };
        let body = self
            .snapshot_valid(key, prio, ttl, call, |b| {
                serde_json::from_value::<T>(b.clone()).is_ok()
            })
            .await?;
        serde_json::from_value(body)
            .map_err(|_| Upstream::new(None, "malformed discovery snapshot").into())
    }

    /// The person `id` as `p` describes it, from its snapshot or the provider.
    pub async fn person(
        &self,
        p: Namespace,
        kind: MediaKind,
        id: &str,
        lang: &Resolved,
        prio: Priority,
    ) -> Result<PersonDetails, MetaError> {
        let provider = self.of(p);
        let ttl = provider.snapshot_ttl("person");
        let (id_owned, lang_owned) = (id.to_owned(), lang.clone());
        let call = move || {
            async move {
                let d = provider.fetch_person(&id_owned, &lang_owned, prio).await?;
                Ok(serde_json::to_value(d).unwrap_or_default())
            }
            .boxed()
        };
        let body = self
            .snapshot_valid(
                self.key(p, "person", kind, id, lang),
                prio,
                ttl,
                call,
                |b| serde_json::from_value::<PersonDetails>(b.clone()).is_ok(),
            )
            .await?;
        serde_json::from_value(body)
            .map_err(|_| Upstream::new(None, "malformed person details").into())
    }

    /// `find_by` through the snapshot store: a hit and a miss both answer from it until `snapshotTtlSecs["find-by"]`.
    pub async fn find_by(
        &self,
        p: Namespace,
        source: Namespace,
        id: &str,
        lang: &Resolved,
        prio: Priority,
    ) -> Result<Option<(String, MediaKind)>, MetaError> {
        let provider = self.of(p);
        let ttl = provider.snapshot_ttl("find-by");
        let (id_owned, lang_owned) = (id.to_owned(), lang.clone());
        let call = move || {
            async move {
                let found = provider
                    .find_by(source, &id_owned, &lang_owned, prio)
                    .await?;
                Ok(found.map_or(
                    Value::Null,
                    |(id, kind)| serde_json::json!({"id": id, "kind": kind.as_str()}),
                ))
            }
            .boxed()
        };
        let mut key = self.key(p, "find-by", MediaKind::Book, id, lang);
        key.id = format!("{}:{id}", source.as_str());
        let body = self.snapshot(key, prio, ttl, call).await?;
        Ok(body["id"]
            .as_str()
            .zip(body["kind"].as_str().and_then(MediaKind::parse))
            .map(|(id, kind)| (id.to_owned(), kind)))
    }

    /// A record not expired answers without a call; else `fetch` runs once, in its own task, for every
    /// concurrent caller of `key` and `prio`, and the task stores the answer unless `ttl` is zero
    /// (`None`: never expires).
    pub async fn snapshot(
        &self,
        key: Key,
        prio: Priority,
        ttl: Option<Duration>,
        fetch: impl FnOnce() -> Call,
    ) -> Result<Value, MetaError> {
        self.snapshot_valid(key, prio, ttl, fetch, |_| true).await
    }

    /// `snapshot` where a stored body that `valid` rejects counts as a miss.
    async fn snapshot_valid(
        &self,
        key: Key,
        prio: Priority,
        ttl: Option<Duration>,
        fetch: impl FnOnce() -> Call,
        valid: impl Fn(&Value) -> bool,
    ) -> Result<Value, MetaError> {
        let store_it = ttl != Some(Duration::ZERO);
        if store_it
            && let Some(body) = self.cached(&key).await?
            && valid(&body)
        {
            return Ok(body);
        }
        let flight = {
            let mut flights = self.flights.lock_clean();
            flights
                .entry((key.clone(), prio))
                .or_insert_with(|| {
                    let (flights, db, call) = (self.flights.clone(), self.db.clone(), fetch());
                    let task = tokio::spawn(async move {
                        let _release = Release {
                            flights,
                            key: (key.clone(), prio),
                        };
                        let r = call.await;
                        if let Ok(body) = &r
                            && store_it
                            && let Err(e) = store(&db, &key, body, ttl).await
                        {
                            tracing::warn!("metadata snapshot of {}: {e}", key.id);
                        }
                        r
                    });
                    async move {
                        task.await.unwrap_or_else(|e| {
                            tracing::warn!("metadata provider call: {e}");
                            Err(Upstream::new(None, "provider call aborted"))
                        })
                    }
                    .boxed()
                    .shared()
                })
                .clone()
        };
        Ok(flight.await?)
    }

    async fn cached(&self, k: &Key) -> sqlx::Result<Option<Value>> {
        sqlx::query_scalar!(
            r#"SELECT body AS "body!" FROM metadata_snapshots
               WHERE provider = $1 AND resource = $2 AND kind = $3 AND "externalId" = $4 AND language = $5
                 AND ("expiresAt" IS NULL OR "expiresAt" > now())"#,
            k.provider.as_str(),
            k.resource,
            k.kind.as_str(),
            k.id,
            k.language
        )
        .fetch_optional(&self.db)
        .await
    }
}

async fn store(
    db: &sqlx::PgPool,
    k: &Key,
    body: &Value,
    ttl: Option<Duration>,
) -> sqlx::Result<()> {
    sqlx::query!(
        r#"INSERT INTO metadata_snapshots (provider, resource, kind, "externalId", language, body, "expiresAt")
               VALUES ($1, $2, $3, $4, $5, $6, now() + make_interval(secs => $7))
               ON CONFLICT (provider, resource, kind, "externalId", language) DO UPDATE
               SET body = EXCLUDED.body, "fetchedAt" = now(), "expiresAt" = EXCLUDED."expiresAt""#,
        k.provider.as_str(),
        k.resource,
        k.kind.as_str(),
        k.id,
        k.language,
        body,
        ttl.map(|t| t.as_secs_f64())
    )
    .execute(db)
    .await?;
    Ok(())
}

/// Deletes the snapshots expired for more than 30 days (`metadata-orchestrator.md` rule 33).
pub async fn prune_snapshots(db: &sqlx::PgPool) -> sqlx::Result<u64> {
    let r = sqlx::query!(
        r#"DELETE FROM metadata_snapshots WHERE "expiresAt" < now() - interval '30 days'"#
    )
    .execute(db)
    .await?;
    Ok(r.rows_affected())
}
