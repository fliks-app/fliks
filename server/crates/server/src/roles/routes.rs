use super::{db, grants};
use crate::{
    access::LimitsPatch,
    http::{
        AppError,
        auth::Authed,
        validate::{PathParams, ValidJson, from_value},
    },
    libraries::paths_visible,
    state::AppState,
};
use axum::{Json, extract::State, http::StatusCode};
use fliks_domain::acl::{Action, Subject};
use serde::Deserialize;
use serde_json::Value;

type Res<T> = Result<T, AppError>;

/// Raw JSON per field (`null` kept as `Some(Null)`): class-validator's messages are built in `Dto::parse`.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct RawDto {
    #[serde(default, deserialize_with = "present")]
    name: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    permissions: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    is_default: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    default_library_ids: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    limits: Option<Value>,
}

fn present<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<Value>, D::Error> {
    Value::deserialize(d).map(Some)
}

#[derive(Default)]
struct Dto {
    name: Option<String>,
    permissions: Option<Vec<String>>,
    is_default: Option<bool>,
    default_library_ids: Option<Vec<i32>>,
    limits: Option<LimitsPatch>,
}

fn int(v: &Value) -> Option<i64> {
    v.as_i64()
        .or_else(|| v.as_f64().filter(|f| f.fract() == 0.0).map(|f| f as i64))
}

impl Dto {
    /// `CreateRoleDto` (`create`: name and permissions required) / `UpdateRoleDto`.
    fn parse(body: Value, create: bool) -> Res<Self> {
        let raw: RawDto = from_value(body)?;
        let mut msgs = vec![];
        let mut dto = Self::default();

        match raw.name {
            Some(Value::String(s)) => dto.name = Some(s),
            None if !create => {}
            _ => msgs.push("name must be a string".to_owned()),
        }

        match raw.permissions {
            Some(Value::Array(a)) if a.iter().all(Value::is_string) => {
                dto.permissions = Some(
                    a.into_iter()
                        .filter_map(|v| v.as_str().map(String::from))
                        .collect(),
                );
            }
            None if !create => {}
            // `each` on a non-array validates the value itself, so a lone string only fails IsArray.
            other => {
                if !matches!(other, Some(Value::String(_))) {
                    msgs.push("each value in permissions must be a string".into());
                }
                if !matches!(other, Some(Value::Array(_))) {
                    msgs.push("permissions must be an array".into());
                }
            }
        }

        match raw.is_default {
            Some(Value::Bool(b)) => dto.is_default = Some(b),
            None => {}
            // A create's null reads as false; on update it is a 400, not a stored NULL.
            Some(Value::Null) if create => {}
            _ => msgs.push("isDefault must be a boolean value".into()),
        }

        match raw.default_library_ids {
            Some(Value::Array(a)) if a.iter().all(|v| int(v).is_some()) => {
                // An id outside i32 matches no library, like an unknown one.
                dto.default_library_ids = Some(
                    a.iter()
                        .filter_map(|v| int(v).and_then(|n| i32::try_from(n).ok()))
                        .collect(),
                );
            }
            None => {}
            Some(Value::Null) => dto.default_library_ids = Some(vec![]),
            other => {
                if !other.as_ref().is_some_and(|v| int(v).is_some()) {
                    msgs.push("each value in defaultLibraryIds must be an integer number".into());
                }
                if !matches!(other, Some(Value::Array(_))) {
                    msgs.push("defaultLibraryIds must be an array".into());
                }
            }
        }

        match raw.limits {
            None => {}
            Some(Value::Null) => msgs.push("limits must be an object".into()),
            Some(v) => {
                let p: LimitsPatch = from_value(v)?;
                p.validate(true)?;
                dto.limits = Some(p);
            }
        }

        if msgs.is_empty() {
            Ok(dto)
        } else {
            Err(AppError::bad_request(msgs))
        }
    }
}

fn forbidden() -> AppError {
    AppError::bare(StatusCode::FORBIDDEN)
}

/// Added strings must come from `GET /roles/permissions`; adding `manage:all` needs an admin.
async fn check_permissions(st: &AppState, a: &Authed, perms: &[String]) -> Res<()> {
    let mut known = None;
    for p in perms {
        if p == "manage:all" {
            if !a.perms.can(Action::Manage, &Subject::All) {
                return Err(forbidden());
            }
            continue;
        }
        if known.is_none() {
            known = Some(grantable(st).await?);
        }
        if !known.as_deref().unwrap_or_default().contains(p) {
            return Err(AppError::bad_request(vec![
                "permissions contains invalid values",
            ]));
        }
    }
    Ok(())
}

pub(crate) async fn grantable(st: &AppState) -> Res<Vec<String>> {
    let mut out: Vec<String> = grants::PERMISSIONS.iter().map(|p| p.to_string()).collect();
    if !st.plugins.opts.disabled {
        out.extend(grants::plugin_grants(&db::plugin_manifests(&st.db).await?));
    }
    Ok(out)
}

#[utoipa::path(get, path = "/api/roles", responses((status = 200)))]
pub(crate) async fn list(State(st): State<AppState>, a: Authed) -> Res<Json<Vec<Value>>> {
    a.require(Action::Read, Subject::Role)?;
    let paths = paths_visible(&a.perms);
    Ok(Json(
        db::list(&st.db)
            .await?
            .into_iter()
            .map(|r| r.json(paths))
            .collect(),
    ))
}

#[utoipa::path(get, path = "/api/roles/permissions", responses((status = 200)))]
pub(crate) async fn permissions(State(st): State<AppState>, a: Authed) -> Res<Json<Vec<String>>> {
    a.require(Action::Manage, Subject::Role)?;
    Ok(Json(grantable(&st).await?))
}

async fn one(st: &AppState, id: i32) -> Res<db::Role> {
    db::find(&st.db, id)
        .await?
        .ok_or_else(|| AppError::not_found(format!("Role #{id} not found")))
}

#[utoipa::path(get, path = "/api/roles/{id}", responses((status = 200)))]
pub(crate) async fn get(
    State(st): State<AppState>,
    a: Authed,
    PathParams(id): PathParams<i32>,
) -> Res<Json<Value>> {
    a.require(Action::Read, Subject::Role)?;
    Ok(Json(one(&st, id).await?.json(paths_visible(&a.perms))))
}

const NAME_TAKEN: &str = "Role name already exists";

#[utoipa::path(post, path = "/api/roles", responses((status = 200)))]
pub(crate) async fn create(
    State(st): State<AppState>,
    a: Authed,
    ValidJson(body): ValidJson<Value>,
) -> Res<(StatusCode, Json<Value>)> {
    a.require(Action::Manage, Subject::Role)?;
    let dto = Dto::parse(body, true)?;
    let (name, perms) = (
        dto.name.unwrap_or_default(),
        dto.permissions.unwrap_or_default(),
    );
    check_permissions(&st, &a, &perms).await?;
    if db::name_taken(&st.db, &name).await? {
        return Err(AppError::conflict(NAME_TAKEN));
    }
    let is_default = dto.is_default.unwrap_or(false);
    let mut tx = st.db.begin().await?;
    if is_default {
        db::clear_default(&mut tx).await?;
    }
    let id = db::insert(&mut tx, &name, &perms, is_default).await?;
    db::set_libraries(&mut tx, id, &dto.default_library_ids.unwrap_or_default()).await?;
    if let Some(limits) = &dto.limits {
        limits.apply(&mut tx, "roles", id).await?;
    }
    tx.commit().await?;
    st.hub.invalidate_scopes();
    let mut role = one(&st, id).await?.json(paths_visible(&a.perms));
    // The freshly loaded libraries carry no profile-id columns here (`roles-create-ok`).
    for lib in role["defaultLibraries"]
        .as_array_mut()
        .into_iter()
        .flatten()
    {
        if let Some(l) = lib.as_object_mut() {
            l.remove("defaultQualityProfileId");
            l.remove("defaultLanguageProfileId");
        }
    }
    Ok((StatusCode::CREATED, Json(role)))
}

#[utoipa::path(put, path = "/api/roles/{id}", responses((status = 200)))]
pub(crate) async fn update(
    State(st): State<AppState>,
    a: Authed,
    PathParams(id): PathParams<i32>,
    ValidJson(body): ValidJson<Value>,
) -> Res<Json<Value>> {
    a.require(Action::Manage, Subject::Role)?;
    let dto = Dto::parse(body, false)?;
    let role = one(&st, id).await?;
    if let Some(p) = &dto.permissions {
        // Grants already on the role (e.g. from a since-removed plugin) may be resent unchecked.
        let added: Vec<String> = p
            .iter()
            .filter(|x| !role.permissions.contains(x))
            .cloned()
            .collect();
        check_permissions(&st, &a, &added).await?;
    }
    let name = dto.name.filter(|n| *n != role.name);
    if let Some(n) = &name
        && db::name_taken(&st.db, n).await?
    {
        return Err(AppError::conflict(NAME_TAKEN));
    }
    let mut tx = st.db.begin().await?;
    if dto.is_default == Some(true) {
        db::clear_default(&mut tx).await?;
    }
    db::update(
        &mut tx,
        id,
        name.as_deref(),
        dto.permissions.as_deref(),
        dto.is_default,
    )
    .await?;
    if let Some(ids) = &dto.default_library_ids {
        db::set_libraries(&mut tx, id, ids).await?;
    }
    if let Some(limits) = &dto.limits {
        limits.apply(&mut tx, "roles", id).await?;
    }
    tx.commit().await?;
    st.hub.invalidate_scopes();
    if dto.permissions.is_some() {
        crate::livetv::session::revoke_lost_access(&st).await;
    }
    Ok(Json(one(&st, id).await?.json(paths_visible(&a.perms))))
}

#[utoipa::path(delete, path = "/api/roles/{id}", responses((status = 200)))]
pub(crate) async fn remove(
    State(st): State<AppState>,
    a: Authed,
    PathParams(id): PathParams<i32>,
) -> Res<StatusCode> {
    a.require(Action::Manage, Subject::Role)?;
    let role = one(&st, id).await?;
    let n = db::user_count(&st.db, id).await?;
    if n > 0 {
        return Err(AppError::conflict(format!(
            "Cannot delete role \"{}\": still assigned to {n} user(s)",
            role.name
        )));
    }
    db::delete(&st.db, id).await?;
    Ok(StatusCode::OK)
}
