//! Recipients of the frames that name library content (`events-hub.md` rule 17a).
use super::Scope;
use crate::{AppState, http::auth::load_users, libraries::visibility_of};
use fliks_domain::acl::{Action, Permissions, Subject};
use std::sync::Arc;

type MediaRow = (Option<i32>, String, Option<i16>);

pub fn init(st: &AppState) {
    let st = st.clone();
    st.hub
        .clone()
        .register_scope_resolver(Arc::new(move |scope, users| {
            let st = st.clone();
            Box::pin(async move { allowed(&st, scope, users).await })
        }));
}

/// A failed lookup admits nobody.
async fn allowed(st: &AppState, scope: Scope, users: Vec<i32>) -> Vec<i32> {
    let Ok(rows) = load_users(&st.db, None, true).await else {
        return vec![];
    };
    let media = match scope {
        Scope::Media(id) => {
            let row: Result<Option<MediaRow>, _> =
                sqlx::query_as(r#"SELECT "libraryId", type, "ageRating" FROM media WHERE id = $1"#)
                    .bind(id)
                    .fetch_optional(&st.db)
                    .await;
            match row {
                Ok(Some(row)) => Some(row),
                _ => return vec![],
            }
        }
        Scope::Settings => None,
    };
    let mut out = vec![];
    for (u, role) in rows.iter().filter(|(u, _)| users.contains(&u.id)) {
        let perms = Permissions::from(
            role.as_ref().map_or(&[][..], |r| &r.permissions),
            u.is_admin,
        );
        let ok = match &media {
            None => perms.can(Action::Read, &Subject::Settings),
            Some((lib, kind, age)) => {
                let all = perms.can(Action::Manage, &Subject::All);
                visibility_of(&st.db, u.id, all)
                    .await
                    .is_ok_and(|v| v.allows(*lib, kind, *age))
            }
        };
        if ok {
            out.push(u.id);
        }
    }
    out
}
