use super::{
    db::{self, Setting, trim_url},
    secrets::{Incoming, Secrets, Write, endpoint_changed, secret_of_endpoint},
};
use crate::http::json::present;
use crate::{
    http::{
        AppError,
        auth::Authed,
        validate::{ValidJson, from_value},
    },
    state::AppState,
};
use axum::{
    Json,
    extract::{Path, State},
    http::StatusCode,
};
use fliks_domain::acl::{Action, Subject};
use serde::Deserialize;
use serde_json::{Value, json};
use sqlx::{Postgres, Transaction};

/// Keys with their own write path (`settings.md` rule 9) and that path's text.
const PROTECTED: [(&str, &str); 13] = [
    (
        "livetv_restricted_groups",
        "PUT /livetv/admin/access/restricted-groups",
    ),
    (
        "livetv_restricted_groups_exempt",
        "PUT /livetv/admin/access/restricted-groups",
    ),
    (
        "livetv_restricted_groups_vanished",
        "PUT /livetv/admin/access/restricted-groups",
    ),
    ("engine_url", "PUT /engine/remote"),
    ("engine_token", "PUT /engine/remote"),
    ("engine_path_mappings", "PUT /engine/remote"),
    (crate::queue::settings::KEY, "PUT /api/optimize/settings"),
    (
        super::branding::LOGO_KEY,
        "POST /api/settings/branding/logo",
    ),
    ("server_name", "PUT /api/settings/branding.server_name"),
    ("images.keyless_until", "/settings/image-links"),
    (
        "plugins.auto_update",
        "PUT /api/plugins/{pluginId}/update-policy",
    ),
    (crate::email::ACCOUNT_KEYS[0], "/api/email/account"),
    (crate::email::ACCOUNT_KEYS[1], "/api/email/account"),
];

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetSetting {
    #[serde(default, deserialize_with = "present")]
    value: Option<Option<String>>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SetBulk {
    #[serde(default)]
    data: Value,
}

fn db_err(e: sqlx::Error) -> AppError {
    tracing::error!(error = %e, "settings query");
    AppError::plain(StatusCode::INTERNAL_SERVER_ERROR, "Internal server error")
}

fn refuse_protected(key: &str) -> Result<(), AppError> {
    match PROTECTED.iter().find(|(k, _)| *k == key) {
        Some((_, path)) => Err(AppError::bad_request(format!(
            "\"{key}\" is managed by its own endpoint: {path}"
        ))),
        None => Ok(()),
    }
}

/// Clears the secret tied to `key` when `key` moves to another endpoint without a new secret
/// beside it, so a test or send never carries the stored secret to the new host.
async fn drop_stale_secret(
    st: &AppState,
    tx: &mut Transaction<'_, Postgres>,
    key: &str,
    new: Option<&str>,
    secret_replaced: bool,
) -> Result<Option<String>, AppError> {
    let Some(secret) = secret_of_endpoint(key).filter(|_| !secret_replaced) else {
        return Ok(None);
    };
    let old = db::text(&st.db, key).await.map_err(db_err)?;
    if !endpoint_changed(old.as_deref(), new) {
        return Ok(None);
    }
    db::set(tx, secret, None).await.map_err(db_err)?;
    Ok(Some(secret.to_owned()))
}

pub(crate) async fn notify(st: &AppState, keys: &[String], origin: Option<&str>) {
    if keys.is_empty() {
        return;
    }
    st.plugins.settings_changed(keys, origin);
    st.metadata.lang.settings_changed(keys);
    if keys.iter().any(|k| k.starts_with("karaoke.")) {
        st.karaoke.wake.notify_one();
    }
    let known = st.namespaces();
    tokio::join!(
        st.engine.settings_changed(keys),
        crate::stream::settings_changed(st, keys),
        st.qoe.settings_changed(keys),
        st.metadata.settings_changed(&known, keys)
    );
    for key in keys {
        st.hub
            .emit_domain(crate::events::DomainEvent::SettingsChanged { key: key.clone() });
    }
}

/// Keys only an admin may write (`settings.access` can be granted to a non-admin role): who can
/// sign in, what code the host may run and how a public share link is protected. The `smtp_*` keys
/// too: who holds the mail server or the public URL receives the password reset links.
const ADMIN_ONLY: [&str; 8] = [
    "password_login",
    "passkey_login",
    "oidc_auto_launch",
    "plugins.allow_unsigned",
    "trusted_proxies",
    "public_url",
    "shares.link_password_required",
    "shares.link_max_days",
];

/// `ADMIN_ONLY` keys need `manage:all`; `password_login` and `oidc_auto_launch` are also checked
/// against the providers that exist.
async fn check_admin_key(
    st: &AppState,
    authed: &Authed,
    key: &str,
    value: Option<&str>,
) -> Result<(), AppError> {
    let mail = crate::email::SETTING_KEYS.contains(&key);
    if !mail && !ADMIN_ONLY.contains(&key) {
        return Ok(());
    }
    // The General page saves `public_url` beside a key that is not admin only.
    if key == "public_url" && db::public_url(&st.db).await.map_err(db_err)? == trim_url(value) {
        return Ok(());
    }
    authed.require(Action::Manage, Subject::All)?;
    if mail
        || [
            "plugins.allow_unsigned",
            "trusted_proxies",
            "public_url",
            "shares.link_password_required",
            "shares.link_max_days",
        ]
        .contains(&key)
    {
        return Ok(());
    }
    if key == "passkey_login" {
        return match value {
            None | Some("true" | "false") => Ok(()),
            _ => Err(AppError::bad_request(vec![
                "passkey_login must be one of the following values: true, false",
            ])),
        };
    }
    let Some(v) = value.map(str::trim).filter(|v| !v.is_empty()) else {
        return Ok(());
    };
    if key == "password_login" {
        if !["everyone", "admins"].contains(&v) {
            return Err(AppError::bad_request(vec![
                "password_login must be one of the following values: everyone, admins",
            ]));
        }
        let enabled =
            sqlx::query_scalar!(r#"SELECT count(*) AS "n!" FROM oidc_providers WHERE enabled"#)
                .fetch_one(&st.db)
                .await
                .map_err(db_err)?;
        if v == "admins" && enabled == 0 {
            return Err(AppError::conflict(
                "Password login can be restricted to admins only with an enabled provider",
            ));
        }
    } else {
        let id: Option<i32> = v.parse().ok();
        let known = sqlx::query_scalar!(
            r#"SELECT EXISTS(SELECT 1 FROM oidc_providers WHERE id = $1 AND enabled) AS "known!""#,
            id
        )
        .fetch_one(&st.db)
        .await
        .map_err(db_err)?;
        if !known {
            return Err(AppError::bad_request(vec![
                "oidc_auto_launch must be empty or the id of an enabled provider",
            ]));
        }
    }
    Ok(())
}

/// Values the engine would reject with its whole config.
fn validate(key: &str, value: &str) -> Result<(), AppError> {
    if key == "users_public_mode" && !["everyone", "lan", "hidden", "never"].contains(&value) {
        return Err(AppError::bad_request(vec![
            "users_public_mode must be one of the following values: everyone, lan, hidden, never",
        ]));
    }
    if key == "trusted_proxies" && !value.trim().is_empty() {
        let ok = serde_json::from_str::<Vec<String>>(value).is_ok_and(|l| {
            l.iter()
                .all(|c| fliks_domain::net::Cidr::parse(c).is_some())
        });
        if !ok {
            return Err(AppError::bad_request(vec![
                "trusted_proxies must be a JSON array of addresses or CIDR ranges",
            ]));
        }
    }
    if key == "shares.link_password_required" && !["true", "false"].contains(&value) {
        return Err(AppError::bad_request(vec![
            "shares.link_password_required must be one of the following values: true, false",
        ]));
    }
    if key == "shares.link_max_days"
        && !value.is_empty()
        && !value.parse::<u16>().is_ok_and(|d| (1..=3650).contains(&d))
    {
        return Err(AppError::bad_request(vec![
            "shares.link_max_days must be a whole number from 1 to 3650",
        ]));
    }
    super::branding::validate(key, value).map_err(|m| AppError::bad_request(vec![m]))?;
    if key == "music.unrequested_tracks" && !["import_unmonitored", "skip"].contains(&value) {
        return Err(AppError::bad_request(vec![
            "music.unrequested_tracks must be one of the following values: import_unmonitored, skip",
        ]));
    }
    if key == crate::acquisition::picker::ORDER_KEY {
        crate::acquisition::picker::validate_order(value)
            .map_err(|m| AppError::bad_request(vec![m]))?;
    }
    if key == "karaoke.aligners" {
        crate::karaoke::aligner::validate_overrides(value)
            .map_err(|m| AppError::bad_request(vec![m]))?;
    }
    crate::karaoke::validate_setting(key, value).map_err(|m| AppError::bad_request(vec![m]))?;
    if key == "karaoke.aligner" {
        crate::karaoke::aligner::validate_mode(value)
            .map_err(|m| AppError::bad_request(vec![m]))?;
    }
    if key == crate::party::ICE_KEY && !value.trim().is_empty() {
        crate::party::parse_ice_servers(value).map_err(|m| AppError::bad_request(vec![m]))?;
    }
    crate::email::validate_setting(key, value).map_err(|m| AppError::bad_request(vec![m]))?;
    crate::system::egress::validate_setting(key, value)
        .map_err(|m| AppError::bad_request(vec![m]))?;
    crate::engine::validate_streaming_setting(key, Some(value))
        .map_err(|m| AppError::bad_request(vec![m]))
}

#[utoipa::path(get, path = "/api/settings", responses((status = 200)))]
pub(crate) async fn list(
    State(st): State<AppState>,
    authed: Authed,
) -> Result<Json<Value>, AppError> {
    authed.require(Action::Manage, Subject::Settings)?;
    let rows = db::all(&st.db).await.map_err(db_err)?;
    let secrets = Secrets::load(&st.db, rows.iter().map(|(k, _)| k.as_str()))
        .await
        .map_err(db_err)?;
    Ok(Json(secrets.redact_all(rows)))
}

#[utoipa::path(get, path = "/api/settings/{key}", responses((status = 200)))]
pub(crate) async fn get_one(
    State(st): State<AppState>,
    authed: Authed,
    Path(key): Path<String>,
) -> Result<Json<Value>, AppError> {
    authed.require(Action::Manage, Subject::Settings)?;
    let row = db::get(&st.db, &key).await.map_err(db_err)?;
    let secrets = Secrets::load(&st.db, [key.as_str()])
        .await
        .map_err(db_err)?;
    let value = row.as_ref().and_then(|r| r.value.as_deref());
    Ok(Json(secrets.redact_one(&key, value)))
}

#[utoipa::path(put, path = "/api/settings/{key}", responses((status = 200)))]
pub(crate) async fn put_one(
    State(st): State<AppState>,
    authed: Authed,
    Path(key): Path<String>,
    ValidJson(body): ValidJson<Value>,
) -> Result<Json<Setting>, AppError> {
    authed.require(Action::Manage, Subject::Settings)?;
    let dto: SetSetting = from_value(body)?;
    refuse_protected(&key)?;
    check_admin_key(
        &st,
        &authed,
        &key,
        dto.value.as_ref().and_then(|v| v.as_deref()),
    )
    .await?;
    if let Some(Some(v)) = &dto.value {
        validate(&key, v)?;
    }
    let incoming = match dto.value {
        None => Incoming::Absent,
        Some(None) => Incoming::Null,
        Some(Some(v)) => Incoming::Text(v),
    };
    let secrets = Secrets::load(&st.db, [key.as_str()])
        .await
        .map_err(db_err)?;
    let mut tx = st.db.begin().await.map_err(db_err)?;
    let stored = db::get(&st.db, &key).await.map_err(db_err)?;
    let mut keys = vec![key.clone()];
    let mut saved = match (secrets.merge(&key, incoming), stored) {
        (Write::Keep, Some(row)) => row,
        (Write::Keep, None) => db::set(&mut tx, &key, None).await.map_err(db_err)?,
        (Write::Set(v), _) => {
            keys.extend(drop_stale_secret(&st, &mut tx, &key, v.as_deref(), false).await?);
            db::set(&mut tx, &key, v.as_deref()).await.map_err(db_err)?
        }
    };
    tx.commit().await.map_err(db_err)?;
    // Every PUT notifies, even when a secret kept its stored value (spec rule 8).
    notify(&st, &keys, None).await;
    if secrets.is_secret(&key) {
        saved.value = None;
    }
    Ok(Json(saved))
}

#[utoipa::path(put, path = "/api/settings", responses((status = 200)))]
pub(crate) async fn put_bulk(
    State(st): State<AppState>,
    authed: Authed,
    ValidJson(body): ValidJson<Value>,
) -> Result<Json<Value>, AppError> {
    authed.require(Action::Manage, Subject::Settings)?;
    let SetBulk { data } = from_value(body)?;
    let Value::Object(data) = data else {
        return Err(AppError::bad_request(vec!["data must be an object"]));
    };
    for (key, value) in &data {
        refuse_protected(key)?;
        let text = (!value.is_null()).then(|| db::pg_text(value));
        check_admin_key(&st, &authed, key, text.as_deref()).await?;
        if let Some(t) = &text {
            validate(key, t)?;
        }
    }
    let secrets = Secrets::load(&st.db, data.keys().map(String::as_str))
        .await
        .map_err(db_err)?;
    let mut tx = st.db.begin().await.map_err(db_err)?;
    let mut keys = Vec::new();
    let mut writes = Vec::new();
    let mut replaced = Vec::new();
    for (key, value) in data {
        let incoming = match value {
            Value::Null => Incoming::Null,
            v => Incoming::Text(db::pg_text(&v)),
        };
        if let Write::Set(v) = secrets.merge(&key, incoming) {
            if v.as_deref().is_some_and(|v| !v.is_empty()) {
                replaced.push(key.clone());
            }
            writes.push((key.clone(), v));
        }
        keys.push(key);
    }
    for (key, v) in &writes {
        let new_secret = secret_of_endpoint(key).is_some_and(|s| replaced.iter().any(|r| r == s));
        keys.extend(drop_stale_secret(&st, &mut tx, key, v.as_deref(), new_secret).await?);
    }
    for (key, v) in writes {
        db::set(&mut tx, &key, v.as_deref()).await.map_err(db_err)?;
    }
    tx.commit().await.map_err(db_err)?;
    notify(&st, &keys, None).await;
    Ok(Json(json!({"ok": true})))
}
