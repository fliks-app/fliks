//! Recipients of the frames that name library content (`events-hub.md` rule 17a).
use super::{Hub, Scope};
use crate::{
    http::auth::load_users,
    libraries::{Visibility, visibility_of},
    sync::MutexExt,
};
use fliks_domain::acl::{Action, Permissions, Subject};
use sqlx::PgPool;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

type MediaRow = (Option<i32>, String, Option<i16>);

/// What a recipient's entry may be wrong for: a write that does not call `Hub::invalidate_scopes`.
const RECIPIENT_TTL: Duration = Duration::from_secs(5);

/// What the frames of one connected user are filtered by.
struct Recipient {
    settings: bool,
    livetv: bool,
    vis: Visibility,
}

type Cache = Arc<Mutex<HashMap<i32, (Instant, Arc<Recipient>)>>>;

/// A hub whose scoped frames are resolved against `db`; without a runtime nothing is delivered.
pub fn hub(db: PgPool) -> Hub {
    let hub = Hub::new();
    if tokio::runtime::Handle::try_current().is_ok() {
        let cache = Cache::default();
        let stale = cache.clone();
        hub.register_scope_resolver(
            Arc::new(move |scope, users| {
                let (db, cache) = (db.clone(), cache.clone());
                Box::pin(async move { allowed(&db, &cache, scope, users).await })
            }),
            Arc::new(move || stale.lock_clean().clear()),
        );
    }
    hub
}

/// The enabled user's recipient entry, from the cache while fresh; `None` for a user that cannot be loaded.
async fn recipient(db: &PgPool, cache: &Cache, id: i32) -> Option<Arc<Recipient>> {
    let fresh = |c: &HashMap<i32, (Instant, Arc<Recipient>)>| {
        c.get(&id)
            .filter(|(at, _)| at.elapsed() < RECIPIENT_TTL)
            .map(|(_, r)| r.clone())
    };
    if let Some(r) = fresh(&cache.lock_clean()) {
        return Some(r);
    }
    let rows = load_users(db, Some(id), true).await.ok()?;
    let (u, role) = rows.first()?;
    let perms = Permissions::from(
        role.as_ref().map_or(&[][..], |r| &r.permissions),
        u.is_admin,
    );
    let all = perms.can(Action::Manage, &Subject::All);
    let r = Arc::new(Recipient {
        settings: perms.can(Action::Read, &Subject::Settings),
        livetv: perms.can(Action::Read, &Subject::LiveTvChannel),
        vis: visibility_of(db, id, all).await.ok()?,
    });
    cache.lock_clean().insert(id, (Instant::now(), r.clone()));
    Some(r)
}

/// A failed lookup admits nobody.
async fn allowed(db: &PgPool, cache: &Cache, scope: Scope, users: Vec<i32>) -> Vec<i32> {
    let media = match scope {
        Scope::Media(id) => {
            let row: Result<Option<MediaRow>, _> =
                sqlx::query_as(r#"SELECT "libraryId", type, "ageRating" FROM media WHERE id = $1"#)
                    .bind(id)
                    .fetch_optional(db)
                    .await;
            match row {
                Ok(Some(row)) => Some(row),
                _ => return vec![],
            }
        }
        Scope::Settings | Scope::LiveTv => None,
    };
    let mut out = vec![];
    for u in users {
        let Some(r) = recipient(db, cache, u).await else {
            continue;
        };
        let ok = match &media {
            None if scope == Scope::LiveTv => r.livetv,
            None => r.settings,
            Some((lib, kind, age)) => r.vis.allows(*lib, kind, *age),
        };
        if ok {
            out.push(u);
        }
    }
    out
}
