//! The request lifecycle of a title as journal lines (`plugins.md` rule 78): read from `requests`, never copied.
use crate::acquisition::journal::{JournalItem, Viewer};
use chrono::{DateTime, Utc};
use serde_json::{Value, json};
use sqlx::{FromRow, PgPool, types::Json};

#[derive(FromRow)]
struct Row {
    id: i32,
    #[sqlx(rename = "userId")]
    user_id: Option<i32>,
    status: String,
    #[sqlx(rename = "createdAt")]
    created: DateTime<Utc>,
    #[sqlx(rename = "decidedAt")]
    decided: Option<DateTime<Utc>>,
    seasons: Option<Json<Value>>,
    wants: Option<Json<Value>>,
    #[sqlx(rename = "declinedReason")]
    reason: Option<String>,
    #[sqlx(rename = "approvedById")]
    decider_id: Option<i32>,
    requester: Option<String>,
    decider: Option<String>,
}

/// The lines of a media's add requests (`requested`, then `approved` or `declined`), or its `added` line when
/// it has none. Names are shown to a request manager and to the requester only.
pub async fn timeline(db: &PgPool, media: i32, who: &Viewer) -> sqlx::Result<Vec<JournalItem>> {
    let rows: Vec<Row> = sqlx::query_as(
        r#"SELECT r.id, r."userId", r.status::text AS status, r."createdAt",
                  r."decidedAt", r.seasons, r.wants, r."declinedReason", r."approvedById",
                  u.username AS requester, ab.username AS decider
           FROM requests r
           LEFT JOIN users u ON u.id = r."userId" LEFT JOIN users ab ON ab.id = r."approvedById"
           WHERE r."mediaId" = $1 AND r.kind = 'add' ORDER BY r."createdAt", r.id"#,
    )
    .bind(media)
    .fetch_all(db)
    .await?;
    if rows.is_empty() {
        let created: Option<DateTime<Utc>> =
            sqlx::query_scalar(r#"SELECT "createdAt" FROM media WHERE id = $1"#)
                .bind(media)
                .fetch_optional(db)
                .await?;
        return Ok(created
            .map(|at| line(at, "added", 0, json!({}), None))
            .into_iter()
            .collect());
    }
    let mut out = vec![];
    for r in rows {
        let named = who.sees_names || r.user_id == Some(who.user);
        let by = |n: &Option<String>| n.clone().filter(|_| named);
        let data = json!({"seasons": r.seasons.map(|s| s.0), "wants": r.wants.map(|w| w.0)});
        let ask = json!({"id": r.id, "by": by(&r.requester), "auto": null, "reason": null});
        out.push(line(r.created, "requested", 0, data, Some(ask)));
        let Some(at) = r.decided.filter(|_| r.status != "pending") else {
            continue;
        };
        let declined = r.status == "declined";
        let auto = (!declined).then(|| r.decider_id.is_some() && r.decider_id == r.user_id);
        let reason = r.reason.filter(|_| declined);
        let decision = json!({"id": r.id, "by": by(&r.decider), "auto": auto, "reason": reason});
        let kind = if declined { "declined" } else { "approved" };
        out.push(line(at, kind, 1, json!({}), Some(decision)));
    }
    Ok(out)
}

fn line(
    at: DateTime<Utc>,
    kind: &str,
    rank: i32,
    data: Value,
    request: Option<Value>,
) -> JournalItem {
    JournalItem {
        at,
        last_at: at,
        repeat: 1,
        kind: kind.to_owned(),
        rank,
        unit: None,
        data,
        queue: None,
        request,
    }
}
