//! Library ACL (`libraries.md` rules 30-34), shared by every route that reads library-scoped data.
use crate::{
    access::{Policy, policy::policy},
    http::{
        AppError,
        auth::{Caller, Principal},
        kinds::Kinds,
    },
};
use sqlx::{PgPool, Postgres, QueryBuilder};

/// Every library id for admins and `manage:all`, else the user's `library_user_access` rows, or a key's
/// libraries; `[]` means no access.
pub async fn accessible_library_ids(db: &PgPool, a: &impl Caller) -> Result<Vec<i32>, sqlx::Error> {
    match a.principal() {
        Principal::User(u) => library_ids_of(db, u.user.id, u.unlimited()).await,
        Principal::Key(k) => Ok(k.libraries.clone()),
    }
}

/// The ids behind `accessible_library_ids`, for callers that hold a user row instead of an `Authed`.
pub async fn library_ids_of(db: &PgPool, user: i32, all: bool) -> Result<Vec<i32>, sqlx::Error> {
    if all {
        return sqlx::query_scalar!(r#"SELECT id AS "id!" FROM libraries ORDER BY id"#)
            .fetch_all(db)
            .await;
    }
    sqlx::query_scalar!(
        r#"SELECT "libraryId" FROM library_user_access WHERE "userId" = $1 ORDER BY id"#,
        user
    )
    .fetch_all(db)
    .await
}

/// What a user may see of the media: the library grants and the age limit (`media_visible`, `libraries.md` rule 34).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Visibility {
    pub libs: Vec<i32>,
    /// Highest `media."ageRating"` of a movie or series; `None` = no limit.
    pub max_age: Option<i16>,
    /// Whether an unrated movie or series passes an age limit.
    pub unrated: bool,
}

impl Visibility {
    /// Library grants without an age limit.
    pub fn in_libs(libs: Vec<i32>) -> Self {
        Self {
            libs,
            max_age: None,
            unrated: true,
        }
    }

    /// Rust twin of the SQL function `media_visible`.
    pub fn allows(&self, lib: Option<i32>, kind: &str, age: Option<i16>) -> bool {
        lib.is_some_and(|l| self.libs.contains(&l))
            && fliks_domain::rating::admits(self.max_age, self.unrated, kind, age)
    }

    /// The library grants alone, for library lists and library-level gates.
    pub fn allows_library(&self, lib: i32) -> bool {
        self.libs.contains(&lib)
    }

    pub fn is_empty(&self) -> bool {
        self.libs.is_empty()
    }

    /// Pushes `media_visible(<lib>, <kind>, <age>, $libs, $max_age, $unrated)` with the three values bound.
    pub fn push_visible(&self, qb: &mut QueryBuilder<Postgres>, lib: &str, kind: &str, age: &str) {
        qb.push(format!("media_visible({lib}, {kind}, {age}, "))
            .push_bind(self.libs.clone())
            .push(", ")
            .push_bind(self.max_age)
            .push(", ")
            .push_bind(self.unrated)
            .push(")");
    }
}

/// The `max_age` and `unrated` arguments of `media_visible` for the recipient `u` (`users`) with role `r`
/// (`roles`) of a per-recipient audience query: the access policy of `access/policy.rs` in SQL.
pub const RECIPIENT_AGE: &str = r#"NULLIF(COALESCE(u."maxAge", r."maxAge"), 99),
                  COALESCE(u."unratedVisible", r."unratedVisible", false)"#;

/// The three SQL arguments of `media_visible` for an optional visibility; `None` = unscoped (the SQL side keeps its
/// `$n::int[] IS NULL OR` wrapper).
pub fn parts(vis: Option<&Visibility>) -> (Option<&[i32]>, Option<i16>, bool) {
    (
        vis.map(|v| v.libs.as_slice()),
        vis.and_then(|v| v.max_age),
        vis.is_none_or(|v| v.unrated),
    )
}

impl Visibility {
    /// The library grants `libs` under `policy`'s age limit.
    pub fn under(libs: Vec<i32>, policy: &Policy) -> Self {
        Self {
            libs,
            max_age: policy.max_age(),
            unrated: policy.unrated_visible(),
        }
    }
}

/// The caller's visibility, built once per request; a key has no age limit.
pub async fn visibility(db: &PgPool, a: &impl Caller) -> Result<Visibility, sqlx::Error> {
    let libs = accessible_library_ids(db, a).await?;
    Ok(match a.user() {
        Some(u) => Visibility::under(libs, &u.policy()),
        None => Visibility::in_libs(libs),
    })
}

/// The scope of a server-wide status read: `None` (everything) for a user, its libraries for a key
/// (`api-keys.md` rule 6).
pub async fn key_scope(db: &PgPool, a: &impl Caller) -> Result<Option<Visibility>, sqlx::Error> {
    match a.principal() {
        Principal::User(_) => Ok(None),
        Principal::Key(_) => visibility(db, a).await.map(Some),
    }
}

/// `visibility` for callers that hold a user row instead of an `Authed`; `all` is `isAdmin` or `manage:all`.
pub async fn visibility_of(db: &PgPool, user: i32, all: bool) -> Result<Visibility, sqlx::Error> {
    let libs = library_ids_of(db, user, all).await?;
    Ok(Visibility::under(libs, &policy(db, user, all).await?))
}

/// 404 `MediaFile #<id> not found` for a missing file or one whose media is hidden from `vis`.
pub async fn assert_file_accessible(
    db: &PgPool,
    file: i32,
    vis: &Visibility,
) -> Result<(), AppError> {
    let ok: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM media_files mf JOIN media m ON m.id = mf."mediaId"
             WHERE mf.id = $1 AND media_visible(m."libraryId", m.type, m."ageRating", $2, $3, $4))"#,
    )
    .bind(file)
    .bind(&vis.libs)
    .bind(vis.max_age)
    .bind(vis.unrated)
    .fetch_one(db)
    .await?;
    ok.then_some(())
        .ok_or_else(|| AppError::not_found(format!("MediaFile #{file} not found")))
}

/// 404 `Media #<id> not found` for a missing media, one without library or hidden from `vis`.
pub async fn assert_media_accessible(
    db: &PgPool,
    media_id: i32,
    vis: &Visibility,
) -> Result<(), AppError> {
    let row: Option<(Option<i32>, String, Option<i16>)> =
        sqlx::query_as(r#"SELECT "libraryId", type, "ageRating" FROM media WHERE id = $1"#)
            .bind(media_id)
            .fetch_optional(db)
            .await?;
    match row {
        Some((lib, kind, age)) if vis.allows(lib, &kind, age) => Ok(()),
        _ => Err(media_not_found(media_id)),
    }
}

/// `assert_media_accessible` that also refuses a media of a kind the client did not declare.
pub async fn assert_media_visible(
    db: &PgPool,
    media_id: i32,
    vis: &Visibility,
    kinds: &Kinds,
) -> Result<(), AppError> {
    let row: Option<(Option<i32>, String, Option<i16>)> =
        sqlx::query_as(r#"SELECT "libraryId", type, "ageRating" FROM media WHERE id = $1"#)
            .bind(media_id)
            .fetch_optional(db)
            .await?;
    match row {
        Some((lib, kind, age)) if vis.allows(lib, &kind, age) && kinds.has_name(&kind) => Ok(()),
        _ => Err(media_not_found(media_id)),
    }
}

pub fn media_not_found(media_id: i32) -> AppError {
    AppError::not_found(format!("Media #{media_id} not found"))
}

/// Whether every item's media is visible to `vis`.
pub async fn items_open(db: &PgPool, items: &[i32], vis: &Visibility) -> sqlx::Result<bool> {
    sqlx::query_scalar(
        r#"SELECT NOT EXISTS (
               SELECT 1 FROM unnest($1::int[]) AS t(id)
               WHERE NOT EXISTS (
                   SELECT 1 FROM items i JOIN media m ON m.id = i."mediaId"
                   WHERE i.id = t.id
                     AND media_visible(m."libraryId", m.type, m."ageRating", $2, $3, $4)))"#,
    )
    .bind(items)
    .bind(&vis.libs)
    .bind(vis.max_age)
    .bind(vis.unrated)
    .fetch_one(db)
    .await
}

#[cfg(test)]
mod tests {
    use super::Visibility;

    #[test]
    fn age_limit_applies_to_movies_and_series_only() {
        let v = Visibility {
            libs: vec![1],
            max_age: Some(12),
            unrated: false,
        };
        assert!(v.allows(Some(1), "movie", Some(12)));
        assert!(!v.allows(Some(1), "movie", Some(16)));
        assert!(!v.allows(Some(1), "series", None));
        assert!(v.allows(Some(1), "book", Some(18)));
        assert!(!v.allows(Some(2), "book", None));
        assert!(!v.allows(None, "book", None));
        assert!(Visibility { unrated: true, ..v }.allows(Some(1), "movie", None));
    }
}
