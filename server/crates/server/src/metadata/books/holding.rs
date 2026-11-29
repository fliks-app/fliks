//! The one meaning of a book already held, and the ISBNs a work links (`book-metadata.md` rules 30, 31).
use super::ANCHOR;
use crate::media::{editions, external_ids};
use fliks_domain::{
    books::isbn,
    external_id::{ExternalProvider, Namespace},
    media::kind::MediaKind,
};
use serde_json::Value;
use sqlx::PgPool;

/// The step of `held` that matched.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum By {
    Id,
    Isbn,
    Position,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Held {
    pub media: i32,
    pub by: By,
}

impl Held {
    /// The holder when its library is one of `readable`, so an answer never names another one.
    pub async fn readable_in(self, db: &PgPool, readable: &[i32]) -> sqlx::Result<Option<Self>> {
        let library: Option<i32> =
            sqlx::query_scalar(r#"SELECT "libraryId" FROM media WHERE id = $1"#)
                .bind(self.media)
                .fetch_optional(db)
                .await?
                .flatten();
        Ok(library.filter(|l| readable.contains(l)).map(|_| self))
    }
}

/// The book holding `(ns, id)` (an edition provider's id sits on an edition, the others on the work),
/// else one of `isbns` on an edition, else the book of `at = (collection, position)` that holds no id of
/// `ns`. Readable or not: callers filter. A position match is held but never a reason to link an id.
pub async fn held(
    db: &PgPool,
    ns: Namespace,
    id: &str,
    isbns: &[String],
    at: Option<(i32, &str)>,
) -> sqlx::Result<Option<Held>> {
    let by_id = match ns {
        Namespace::Core(_) if ns != ANCHOR => editions::media_of_id(db, ns, id).await?,
        _ => external_ids::find(db, MediaKind::Book, ns, id).await?,
    };
    if let Some(media) = by_id {
        return Ok(Some(Held { media, by: By::Id }));
    }
    if !isbns.is_empty() {
        let media: Option<i32> = sqlx::query_scalar(
            r#"SELECT "mediaId" FROM edition_external_ids
               WHERE provider = $1 AND value = ANY($2) ORDER BY "mediaId" LIMIT 1"#,
        )
        .bind(ExternalProvider::Isbn.as_str())
        .bind(isbns)
        .fetch_optional(db)
        .await?;
        if let Some(media) = media {
            return Ok(Some(Held {
                media,
                by: By::Isbn,
            }));
        }
    }
    let Some((collection, position)) = at else {
        return Ok(None);
    };
    let number = position.trim().replace(',', ".");
    let number = number
        .parse::<f64>()
        .ok()
        .filter(|n| n.is_finite() && *n >= 0.0);
    let media: Option<i32> = sqlx::query_scalar(
        r#"SELECT e."mediaId" FROM collection_entries e JOIN media m ON m.id = e."mediaId"
           WHERE e."collectionId" = $1 AND e."itemId" IS NULL AND m.type = $2
             AND (e.position = $3::text::numeric OR e."positionLabel" = $4)
             AND NOT EXISTS (SELECT 1 FROM media_external_ids x
                              WHERE x."mediaId" = e."mediaId" AND x.provider = $5)
           ORDER BY e."mediaId" LIMIT 1"#,
    )
    .bind(collection)
    .bind(MediaKind::Book.as_str())
    .bind(number.map(|n| n.to_string()))
    .bind(position.trim())
    .bind(ns.as_str())
    .fetch_optional(db)
    .await?;
    Ok(media.map(|media| Held {
        media,
        by: By::Position,
    }))
}

/// ISBN-13 prefixes of the registration groups of a language.
fn prefixes(language: &str) -> &'static [&'static str] {
    match language {
        "fr" => &["9782", "97910"],
        "en" => &["9780", "9781"],
        "de" => &["9783"],
        "ja" => &["9784"],
        "es" => &["97884"],
        "it" => &["97888"],
        "pt" => &["97885", "978972", "978989"],
        "nl" => &["97890"],
        _ => &[],
    }
}

/// The most ISBNs of a work that are linked to its edition.
pub const MAX_ISBNS: usize = 3;

/// Every valid ISBN-13 of a work record (`isbn13`), each once.
pub fn all_isbns(work: &Value) -> Vec<String> {
    let mut all: Vec<String> = vec![];
    for i in work
        .get("isbn13")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|v| isbn::parse(v.as_str()?))
    {
        if !all.contains(&i.isbn13) {
            all.push(i.isbn13);
        }
    }
    all
}

/// The ISBNs linked to a work's edition and read by `work_of`: those of `language` first, at most [`MAX_ISBNS`].
pub fn isbns(work: &Value, language: &str) -> Vec<String> {
    let mut all = all_isbns(work);
    let own = prefixes(language);
    all.sort_by_key(|i| !own.iter().any(|p| i.starts_with(p)));
    all.truncate(MAX_ISBNS);
    all
}
