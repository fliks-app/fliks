//! The request lifecycle (`requests.md` rules 32-42): what happens to requests when the media side moves.
use super::{db, services};
use crate::{events::DomainEvent, http::AppError, profiles, state::AppState};
use fliks_domain::media::{family::Family, kind::MediaKind};
use serde_json::json;
use sqlx::PgConnection;
use std::{collections::BTreeSet, sync::Arc};

type Res<T> = Result<T, AppError>;

/// The media row a hook reads; the rest is read from the database.
#[derive(Debug, Clone)]
pub struct MediaRef {
    pub id: i32,
    pub media_type: MediaKind,
    pub monitored: bool,
}

/// Handed to the media write side, which calls the hooks as plain calls (rule 42).
#[derive(Clone)]
pub struct Lifecycle {
    st: AppState,
}

fn warn(hook: &str, r: Res<()>) {
    if let Err(e) = r {
        tracing::warn!("request lifecycle {hook} failed: {e:?}");
    }
}

impl Lifecycle {
    pub fn of(st: &AppState) -> Self {
        Self { st: st.clone() }
    }

    /// After the media row is committed, before the import returns.
    pub async fn on_media_imported(&self, media: MediaRef, added_by: Option<i32>) {
        warn(
            "on_media_imported",
            self.media_imported(&media, added_by).await,
        );
    }

    /// Inside the media delete's transaction, before the row goes; the caller announces the ids once it commits.
    pub async fn on_media_removed(
        &self,
        tx: &mut PgConnection,
        media: &MediaRef,
    ) -> Result<Vec<i32>, sqlx::Error> {
        db::resolve_removed(tx, media.id).await
    }

    /// `request.changed` for the rows a hook moved.
    pub async fn announce(&self, ids: &[i32]) {
        services::announce(&self.st, ids).await;
    }

    pub async fn on_media_monitor_change(&self, media: MediaRef, was_monitored: bool) {
        if was_monitored && !media.monitored {
            warn(
                "on_media_monitor_change",
                self.retire_linked(media.id, "Media was unmonitored").await,
            );
        }
    }

    pub async fn on_season_monitor_change(
        &self,
        media: MediaRef,
        season: i32,
        was: bool,
        now: bool,
    ) {
        if was && !now {
            warn(
                "on_season_monitor_change",
                self.season_unmonitored(media.id, i64::from(season)).await,
            );
        }
    }

    async fn media_imported(&self, media: &MediaRef, added_by: Option<i32>) -> Res<()> {
        let open = db::in_flight_for_media(&self.st.db, media.id).await?;
        let Some(row) = db::media_by_id(&self.st.db, media.id).await? else {
            return Ok(());
        };
        let have = (row.quality_profile_id, row.language_profile_id);
        let mut touched = false;
        for r in open {
            let want = (r.quality_profile_id, r.language_profile_id);
            if !profiles::envelope_covers(&self.st.db, have, want).await? {
                continue;
            }
            db::adopt(&self.st.db, r.id, media.id, added_by.filter(|u| *u != 0)).await?;
            services::announce(&self.st, &[r.id]).await;
            let seasons = r.scope().filter(|_| media.media_type.has_seasons());
            match r
                .recordings
                .as_deref()
                .filter(|_| media.media_type == MediaKind::Album)
            {
                Some(tracks) => warn(
                    "media_imported",
                    super::flow::want_tracks(&self.st, media.id, tracks, true).await,
                ),
                None => {
                    db::monitor_scope(&self.st, media.id, seasons, r.monitor_new_seasons).await?
                }
            }
            touched = true;
        }
        if touched {
            self.st
                .hub
                .emit_domain(DomainEvent::MediaAcquisitionRequested {
                    media_ids: vec![i64::from(media.id)],
                    reason: "media-imported".into(),
                });
        }
        Ok(())
    }

    /// `acquisition.grabbed`: approved requests of the media start processing (rule 37).
    pub async fn mark_in_progress(
        &self,
        media_id: i32,
        season: Option<i32>,
        family: Family,
    ) -> Res<()> {
        for r in db::linked(&self.st.db, media_id, None, &["approved"]).await? {
            if r.wants
                .as_ref()
                .is_some_and(|w| !w.0.iter().any(|s| s.family == family))
            {
                continue;
            }
            if let Some(s) = season
                && r.scope()
                    .is_some_and(|scope| !scope.contains(&i64::from(s)))
            {
                continue;
            }
            if db::set_status(&self.st.db, r.id, "processing", &["approved"]).await? {
                services::announce(&self.st, &[r.id]).await;
                if r.parent_id.is_none() {
                    services::notify(
                        &self.st,
                        "request.processing",
                        obj(json!({"title": r.title, "mediaType": r.media_type})),
                        None,
                    );
                }
            }
        }
        Ok(())
    }

    /// `import.complete`: requests whose scope is now on disk become available (rule 41).
    pub async fn on_import_complete(&self, media_id: i32) -> Res<()> {
        let active = db::linked(&self.st.db, media_id, None, &["approved", "processing"]).await?;
        if active.is_empty() {
            return Ok(());
        }
        let Some(media) = db::media_by_id(&self.st.db, media_id).await? else {
            return Ok(());
        };
        let (eps, files) = match media.media_type {
            MediaKind::Movie => (vec![], db::file_count(&self.st.db, media_id).await?),
            MediaKind::Series => (db::episodes(&self.st.db, media_id).await?, 0),
            MediaKind::Book | MediaKind::Comic | MediaKind::Album | MediaKind::Podcast => {
                (vec![], 0)
            }
        };
        for r in active {
            let covered = match (media.media_type, &r.wants) {
                (MediaKind::Book, Some(w)) => {
                    db::wants_covered(&self.st.db, media_id, &w.0).await?
                }
                (MediaKind::Album, _) => crate::media::wants::list(&self.st.db, media_id)
                    .await?
                    .iter()
                    .all(|w| w.satisfied),
                (MediaKind::Series, _) => scope_covered(r.scope(), &eps),
                _ => files > 0,
            };
            if !covered {
                continue;
            }
            if db::set_status(&self.st.db, r.id, "available", &["approved", "processing"]).await? {
                services::announce(&self.st, &[r.id]).await;
                if r.parent_id.is_some() {
                    continue;
                }
                services::notify(
                    &self.st,
                    "request.available",
                    obj(json!({"title": r.title, "mediaType": r.media_type})),
                    Some(crate::push::ReqRef {
                        id: r.id,
                        requester: Some(r.user_id),
                        media: Some((media_id, media.media_type)),
                    }),
                );
            }
        }
        Ok(())
    }

    /// Rule 44: the approvals left without a media for `hours` go back to `pending`, their approver told.
    pub(super) async fn give_back_orphans(&self, hours: i32) {
        let orphans = match db::reset_orphans(&self.st.db, hours).await {
            Ok(o) if o.is_empty() => return,
            Ok(o) => o,
            Err(e) => return tracing::warn!("request reconcile failed to reset orphans: {e}"),
        };
        tracing::warn!(
            "request reconcile: {} approved request(s) without media back to pending",
            orphans.len()
        );
        let ids: Vec<i32> = orphans.iter().map(|o| o.id).collect();
        services::announce(&self.st, &ids).await;
        let cut = AppError::internal("import cut short by a restart");
        for o in orphans {
            // an auto-approved requester cannot decide it again
            if let Some(by) = o.by
                && crate::push::approvers(&self.st, o.library)
                    .await
                    .contains(&by)
            {
                services::approval_failed(&self.st, by, o.id, &o.title, &cut).await;
            }
        }
    }

    /// Rule 44: `on_import_complete` over every media with an open request, for events that never arrived.
    pub async fn reconcile(&self) {
        self.give_back_orphans(1).await;
        self.complete_open().await;
    }

    async fn complete_open(&self) {
        let st = self.st.clone();
        tokio::spawn(async move { super::series::resume_all(&st).await });
        let ids = match db::media_with_open_adds(&self.st.db).await {
            Ok(ids) => ids,
            Err(e) => return tracing::warn!("request reconcile failed: {e}"),
        };
        for id in ids {
            if let Err(e) = self.on_import_complete(id).await {
                tracing::warn!("request reconcile failed for media#{id}: {e:?}");
            }
        }
    }

    /// Retires the ADD requests linked to the media (rules 38, 40).
    async fn retire_linked(&self, media_id: i32, reason: &str) -> Res<()> {
        let mut c = self.st.db.acquire().await?;
        let ids = db::retire_linked(&mut c, media_id, reason).await?;
        services::announce(&self.st, &ids).await;
        Ok(())
    }

    /// Rule 39: a request scoped to the season is declined (`removed` once available), a wider one loses it;
    /// a whole-series request keeps the other monitored seasons so this one can be requested again.
    async fn season_unmonitored(&self, media_id: i32, season: i64) -> Res<()> {
        let statuses = [db::IN_FLIGHT.as_slice(), &["available"]].concat();
        let mut whole: Option<Vec<i64>> = None;
        for r in db::linked(&self.st.db, media_id, None, &statuses).await? {
            let scope = match r.scope() {
                Some(s) => s.to_vec(),
                None if r.media_type.has_seasons() => {
                    if whole.is_none() {
                        whole = Some(db::monitored_seasons(&self.st.db, media_id, season).await?);
                    }
                    whole.clone().unwrap_or_default()
                }
                None => continue,
            };
            if !scope.contains(&season) {
                continue;
            }
            let rest: Vec<i64> = scope.into_iter().filter(|n| *n != season).collect();
            if rest.is_empty() && r.status == "available" {
                db::remove_unlink(&self.st.db, r.id).await?;
                services::announce(&self.st, &[r.id]).await;
            } else if rest.is_empty() {
                let reason = format!("Season {season} was unmonitored");
                db::decline_unlink(&self.st.db, r.id, &reason).await?;
                services::announce(&self.st, &[r.id]).await;
            } else {
                db::trim_seasons(&self.st.db, r.id, &rest).await?;
            }
        }
        Ok(())
    }
}

fn obj(v: serde_json::Value) -> serde_json::Map<String, serde_json::Value> {
    match v {
        serde_json::Value::Object(o) => o,
        _ => Default::default(),
    }
}

/// `isRequestScopeCovered` for a series: every monitored episode of the monitored scoped seasons is on
/// disk; a scope with nothing to check is not covered.
pub(super) fn scope_covered(scope: Option<&[i64]>, eps: &[db::Ep]) -> bool {
    let mut seasons: Vec<i32> = eps.iter().map(|e| e.season_number).collect();
    seasons.dedup();
    let mut checked = false;
    for s in seasons {
        if scope.is_some_and(|sc| !sc.contains(&i64::from(s))) {
            continue;
        }
        let in_season: Vec<&db::Ep> = eps.iter().filter(|e| e.season_number == s).collect();
        if !in_season.iter().any(|e| e.season_monitored) {
            continue;
        }
        let monitored: Vec<&&db::Ep> = in_season.iter().filter(|e| e.monitored).collect();
        if monitored.is_empty() {
            continue;
        }
        checked = true;
        let disk: BTreeSet<i32> = in_season
            .iter()
            .filter(|e| e.has_file)
            .map(|e| e.number)
            .collect();
        if !monitored.iter().all(|e| disk.contains(&e.number)) {
            return false;
        }
    }
    checked
}

/// One reconcile at startup, then hourly (rule 44); the cron timer dies with the runtime. Awaited before the
/// server listens: no import is alive yet, so the age of an approval does not matter.
pub async fn spawn_reconcile(st: &AppState) {
    let (lc, st) = (Lifecycle::of(st), st.clone());
    let first = lc.clone();
    first.give_back_orphans(0).await;
    tokio::spawn(async move { first.complete_open().await });
    crate::problems::reconcile(&st);
    crate::jobs::spawn_cron(
        "0 * * * *",
        crate::jobs::server_tz(),
        chrono::Utc::now,
        move || {
            let lc = lc.clone();
            tokio::spawn(async move { lc.reconcile().await });
            crate::problems::reconcile(&st);
        },
    );
}

/// The two event subscriptions of rule 34: `acquisition.imported` and `acquisition.grabbed`. A lag runs
/// the reconcile of rule 43.
pub fn spawn(st: &AppState) {
    let (lc, on_lag) = (Lifecycle::of(st), Lifecycle::of(st));
    let on_event = move |ev: &Arc<DomainEvent>| match &**ev {
        DomainEvent::AcquisitionImported { media_id, .. } => {
            let Ok(id) = i32::try_from(*media_id) else {
                return;
            };
            let lc = lc.clone();
            tokio::spawn(async move {
                if let Err(e) = lc.on_import_complete(id).await {
                    tracing::warn!("onImportComplete failed for media#{id}: {e:?}");
                }
            });
        }
        DomainEvent::AcquisitionGrabbed {
            media_id,
            family,
            season_number,
            ..
        } => {
            let (lc, family) = (lc.clone(), *family);
            let Ok(id) = i32::try_from(*media_id) else {
                return;
            };
            let season = season_number.and_then(|s| i32::try_from(s).ok());
            tokio::spawn(async move {
                if let Err(e) = lc.mark_in_progress(id, season, family).await {
                    tracing::warn!("markInProgress failed for media#{id}: {e:?}");
                }
            });
        }
        _ => {}
    };
    let on_lag = move |_: u64| {
        let lc = on_lag.clone();
        tokio::spawn(async move { lc.reconcile().await });
    };
    tokio::spawn(crate::events::listen(
        "request lifecycle",
        st.hub.subscribe_domain(),
        on_event,
        on_lag,
    ));
}
