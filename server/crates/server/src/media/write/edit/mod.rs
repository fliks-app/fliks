//! `PATCH <level>/metadata` (`docs/spec/metadata-orchestrator.md` rules 43-46): `set` writes and locks, `unlock` frees.
mod edition;
mod group;
mod item;
mod media;

pub use edition::*;
pub use group::*;
pub use item::*;
pub use media::*;

use crate::{http::AppError, media::service::body::Body};
use serde_json::{Map, Value, json};

pub(crate) const MAX_TITLE: usize = 500;
pub(crate) const MAX_OVERVIEW: usize = 10_000;
pub(crate) const MAX_SHORT: usize = 255;
const MAX_LIST: usize = 200;

pub(crate) fn bad(msg: String) -> AppError {
    AppError::bad_request(vec![msg])
}

/// A body of `{ set, unlock }`: `set` keys are one of `set_keys`, `unlock` names one of `lock_keys` that `set` leaves alone.
pub(crate) struct Edit {
    pub set: Body,
    pub unlock: Vec<String>,
}

pub(crate) fn parse(v: Value, set_keys: &[&str], lock_keys: &[&str]) -> Result<Edit, AppError> {
    let b = Body::new(v, &["set", "unlock"])?;
    let set = match b.0.get("set") {
        None => Body(Map::new(), "set.".to_owned()),
        Some(v @ Value::Object(_)) => Body::nested(v.clone(), set_keys, "set.")?,
        Some(_) => return Err(bad("set must be an object".to_owned())),
    };
    let unlock = b.strings("unlock")?.flatten().unwrap_or_default();
    for n in &unlock {
        if !lock_keys.contains(&n.as_str()) || set.has(n) {
            return Err(bad(format!(
                "unlock must be fields of this level that set does not write: {n}"
            )));
        }
    }
    if set.0.is_empty() && unlock.is_empty() {
        return Err(bad("Provide at least one of set or unlock".to_owned()));
    }
    Ok(Edit { set, unlock })
}

fn too_long(k: &str, max: usize) -> AppError {
    bad(format!(
        "{k} must be shorter than or equal to {max} characters"
    ))
}

/// A text value, trimmed; `""` and `null` clear it unless `clearable` is false (a 400 then).
pub(crate) fn text(
    b: &Body,
    k: &str,
    clearable: bool,
    max: usize,
) -> Result<Option<Option<String>>, AppError> {
    b.str(k)?
        .map(|v| v.map(|s| s.trim().to_owned()).filter(|s| !s.is_empty()))
        .map(|v| match v {
            None if !clearable => Err(bad(format!("{}{k} should not be empty", b.1))),
            Some(s) if s.chars().count() > max => Err(too_long(k, max)),
            v => Ok(v),
        })
        .transpose()
}

/// A `YYYY-MM-DD` date (a longer ISO 8601 string is cut); `null` clears it.
pub(crate) fn day(b: &Body, k: &str) -> Result<Option<Option<String>>, AppError> {
    b.str(k)?
        .map(|v| {
            v.map(|s| {
                chrono::NaiveDate::parse_from_str(s.get(..10).unwrap_or(&s), "%Y-%m-%d")
                    .map(|d| d.to_string())
                    .map_err(|_| bad(format!("{}{k} must be a YYYY-MM-DD date", b.1)))
            })
            .transpose()
        })
        .transpose()
}

/// A list of distinct trimmed non-empty names; `null` is an empty list.
pub(crate) fn names(b: &Body, k: &str, max: usize) -> Result<Option<Vec<String>>, AppError> {
    let Some(list) = b.strings(k)? else {
        return Ok(None);
    };
    let mut out: Vec<String> = vec![];
    for s in list.unwrap_or_default() {
        let s = s.trim().to_owned();
        if s.is_empty() || s.chars().count() > max {
            return Err(bad(format!(
                "each value in {}{k} must be 1 to {max} characters",
                b.1
            )));
        }
        if !out.contains(&s) {
            out.push(s);
        }
    }
    if out.len() > MAX_LIST {
        return Err(bad(format!(
            "{}{k} must have at most {MAX_LIST} values",
            b.1
        )));
    }
    Ok(Some(out))
}

/// `fieldSources` of a level that keeps only its locked names: a hand edit has no provider.
pub(crate) fn sources(locked: &[String]) -> Value {
    Value::Object(
        locked
            .iter()
            .map(|n| (n.clone(), json!({"provider": null, "locked": true})))
            .collect(),
    )
}

/// Replaces the credits of `role` on the work (`edition` `None`) or an edition, an empty list clearing them.
pub(crate) async fn set_credits(
    c: &mut sqlx::PgConnection,
    media: i32,
    edition: Option<i32>,
    role: &str,
    list: &[String],
) -> sqlx::Result<()> {
    if list.is_empty() {
        sqlx::query(
            r#"DELETE FROM media_credits WHERE "mediaId" = $1 AND role = $2 AND "editionId" IS NOT DISTINCT FROM $3"#,
        )
        .bind(media)
        .bind(role)
        .bind(edition)
        .execute(c)
        .await?;
        return Ok(());
    }
    let list: Vec<(String, Option<String>)> = list.iter().map(|n| (n.clone(), None)).collect();
    crate::metadata::books::link::replace_credits(c, media, edition, role, None, &list).await
}
