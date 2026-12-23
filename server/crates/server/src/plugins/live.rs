//! Live plays pushed to the plugins their user linked (`plugins.md` rule 86).
use super::ratings::{DETAILS, ITEM_IDS, UNIT, WORK_IDS};
use super::runtime::PluginRt;
use crate::presence::{Change, PlayEvent};
use crate::state::AppState;
use serde_json::{Value, json};
use sqlx::PgPool;
use std::sync::Arc;
use tokio::sync::broadcast::error::RecvError;

pub fn spawn(st: &AppState) {
    let (st, mut rx) = (st.clone(), st.presence.plays());
    tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(e) => {
                    if let Err(err) = deliver(&st, &e).await {
                        tracing::warn!(session = %e.session_id, "live play not sent: {err}");
                    }
                }
                Err(RecvError::Lagged(n)) => {
                    listeners(&st).iter().for_each(|rt| rt.drop_events(n));
                }
                Err(RecvError::Closed) => return,
            }
        }
    });
}

fn listeners(st: &AppState) -> Vec<Arc<PluginRt>> {
    let mut live = st.plugins.live();
    live.retain(|rt| rt.sh.scopes.iter().any(|s| s == "playback:live"));
    live
}

async fn deliver(st: &AppState, e: &PlayEvent) -> sqlx::Result<()> {
    let to = listeners(st);
    if to.is_empty() {
        return Ok(());
    }
    let ids: Vec<&str> = to.iter().map(|rt| &*rt.sh.id).collect();
    let linked: Vec<String> = sqlx::query_scalar(
        r#"SELECT l."pluginId" FROM plugin_user_links l JOIN users u ON u.id = l."userId"
           WHERE l."userId" = $1 AND l."pluginId" = ANY($2) AND u.enabled"#,
    )
    .bind(e.user_id)
    .bind(&ids)
    .fetch_all(&st.db)
    .await?;
    if linked.is_empty() {
        return Ok(());
    }
    let Some(mut payload) = item(&st.db, e.item_id).await? else {
        return Ok(());
    };
    let name = match e.change {
        Change::Started => "playback.started",
        Change::Paused => "playback.paused",
        Change::Completed => "playback.completed",
        Change::Stopped => "playback.stopped",
    };
    payload["type"] = json!(name);
    payload["userId"] = json!(e.user_id);
    payload["sessionId"] = json!(e.session_id);
    payload["positionSeconds"] = json!(e.position);
    payload["durationSeconds"] = json!(e.duration);
    payload["completed"] = json!(e.completed);
    payload["atMs"] = json!(e.at_ms as i64);
    let payload = payload.to_string();
    for rt in to
        .iter()
        .filter(|rt| linked.iter().any(|l| **l == *rt.sh.id))
    {
        rt.push_event(name, &payload);
    }
    Ok(())
}

#[derive(sqlx::FromRow)]
struct Row {
    kind: String,
    group: Option<i32>,
    number: Option<f64>,
    label: Option<String>,
    provs: Vec<String>,
    vals: Vec<String>,
    iprovs: Vec<String>,
    ivals: Vec<String>,
}

/// The `kind`, `ids`, `itemIds` and `unit` of an item, named as in `ratings-list`.
async fn item(db: &PgPool, id: i32) -> sqlx::Result<Option<Value>> {
    let sql = format!(
        r#"SELECT m.type AS kind, {UNIT}, x.provs, x.vals, y.provs AS iprovs, y.vals AS ivals
           FROM items i JOIN media m ON m.id = i."mediaId"
           LEFT JOIN item_groups g ON g.id = i."groupId"
           {DETAILS} {WORK_IDS} {ITEM_IDS}
           WHERE i.id = $1"#
    );
    let row: Option<Row> = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(id)
        .fetch_optional(db)
        .await?;
    let ids = |provs: Vec<String>, vals: Vec<String>| -> Vec<Value> {
        let pairs = provs.into_iter().zip(vals);
        pairs
            .map(|(provider, value)| json!({"provider": provider, "value": value}))
            .collect()
    };
    Ok(row.map(|r| {
        let unit = (r.group.is_some() || r.number.is_some())
            .then(|| json!({"group": r.group, "number": r.number, "label": r.label}));
        json!({
            "kind": r.kind, "ids": ids(r.provs, r.vals), "itemIds": ids(r.iprovs, r.ivals), "unit": unit,
        })
    }))
}
