//! `subtitle.*` events go to the media's viewers and their notifications and Emby refreshes.
use crate::{events::SseEvent, libraries::acl::RECIPIENT_AGE, state::AppState};

/// Enabled users who can see the media's library, plus those who see every library.
pub async fn viewers_for_media(st: &AppState, media_id: i32) -> Vec<i32> {
    let sql = format!(
        r#"SELECT u.id FROM users u LEFT JOIN roles r ON r.id = u."roleId"
           WHERE u.enabled AND (u."isAdmin" OR r.permissions ? 'manage:all'
             OR EXISTS (SELECT 1 FROM media m WHERE m.id = $1 AND media_visible(
                  m."libraryId", m.type, m."ageRating",
                  ARRAY(SELECT a."libraryId" FROM library_user_access a WHERE a."userId" = u.id),
                  {RECIPIENT_AGE})))
           ORDER BY u.id"#
    );
    let r = sqlx::query_scalar::<_, i32>(sqlx::AssertSqlSafe(sql))
        .bind(media_id)
        .fetch_all(&st.db)
        .await;
    r.unwrap_or_else(|e| {
        tracing::error!(error = %e, "subtitle event audience");
        vec![]
    })
}

pub async fn emit(st: &AppState, media_id: i32, ev: SseEvent) {
    let ids = viewers_for_media(st, media_id).await;
    if !ids.is_empty() {
        st.hub.emit_to_users(&ids, ev);
    }
}

pub async fn list_changed(st: &AppState, media_id: i32) {
    emit(
        st,
        media_id,
        SseEvent::SubtitleListChanged {
            media_id: media_id.into(),
        },
    )
    .await;
}
