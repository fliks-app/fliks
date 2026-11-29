//! The `PodcastRefresh` job (`docs/spec/podcasts.md`): the followed shows read again for new episodes.
use super::refresh_show;
use crate::{media::service::search_added, state::AppState};
use fliks_domain::metadata::limiter::Priority;

pub async fn run(st: &AppState) -> Result<(), String> {
    let shows: Vec<i32> = sqlx::query_scalar(
        r#"SELECT m.id FROM media m WHERE m.type = 'podcast' AND m.monitored
             AND EXISTS (SELECT 1 FROM media_external_ids x WHERE x."mediaId" = m.id)
           ORDER BY m.id"#,
    )
    .fetch_all(&st.db)
    .await
    .map_err(|e| e.to_string())?;
    let (mut added, mut failed) = (0, 0);
    for id in &shows {
        match refresh_show(st, *id, Priority::Background).await {
            Ok(Some(n)) if n > 0 => {
                added += n;
                search_added(st, *id).await;
            }
            Ok(_) => {}
            Err(e) => {
                failed += 1;
                tracing::warn!("PodcastRefresh: show #{id} not read: {}", e.text());
            }
        }
    }
    tracing::info!(
        "PodcastRefresh: {added} episode(s) added over {} show(s), {failed} failed",
        shows.len()
    );
    if failed > 0 && failed == shows.len() {
        return Err("every show failed".into());
    }
    Ok(())
}
