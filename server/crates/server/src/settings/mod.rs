//! `/api/settings/*` (`docs/spec/settings.md`): flat KV store over `app_settings`, secrets redacted.
pub mod branding;
pub mod checklist;
mod db;
pub mod image_links;
mod routes;
mod secrets;

use crate::state::AppState;
use axum::{
    Router,
    routing::{get, post},
};

pub use db::{
    delete_keys, flag, list, number, number_of, public_url, replace, text, texts, try_flag,
    with_prefix,
};
pub use routes::*;
pub use secrets::plugin_secret_keys;

/// A write on behalf of `origin` (a plugin's `config.set`, an import): the row, then the same
/// change notification as a `PUT`, the writer excluded from its own `config-changed`.
pub async fn write(
    st: &AppState,
    entries: &[(String, Option<String>)],
    origin: Option<&str>,
) -> sqlx::Result<()> {
    let mut tx = st.db.begin().await?;
    for (k, v) in entries {
        db::set(&mut tx, k, v.as_deref()).await?;
    }
    tx.commit().await?;
    let keys: Vec<String> = entries.iter().map(|(k, _)| k.clone()).collect();
    routes::notify(st, &keys, origin).await;
    Ok(())
}

/// One row inside the caller's transaction; `notify_changed` once it commits.
pub async fn set_in(
    tx: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    key: &str,
    value: Option<&str>,
) -> sqlx::Result<()> {
    db::set(tx, key, value).await.map(drop)
}

pub async fn notify_changed(st: &AppState, keys: &[String], origin: Option<&str>) {
    routes::notify(st, keys, origin).await;
}

pub fn router() -> Router<AppState> {
    let logo = post(branding::upload_logo)
        .delete(branding::clear_logo)
        .layer(crate::images::upload::body_limit());
    checklist::router()
        .merge(image_links::router())
        .route("/api/settings/branding/logo", logo)
        .route("/api/settings", get(routes::list).put(routes::put_bulk))
        .route(
            "/api/settings/{key}",
            get(routes::get_one).put(routes::put_one),
        )
}
