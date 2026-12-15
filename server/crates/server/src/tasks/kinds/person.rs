//! One provider refresh per person (`docs/spec/persons.md` rule 10).
use crate::{
    persons::service,
    tasks::{
        TaskError,
        kinds::{Dup, Duplicates, Kind, Limit, Restart},
        model::band,
    },
};
use futures_util::FutureExt;
use serde_json::Value;

fn person_key(p: &Value) -> Option<String> {
    Some(format!("refresh-person:{}", p["personId"].as_i64()?))
}

pub fn kinds() -> Vec<Kind> {
    vec![Kind {
        body: Some(|ctx| {
            async move {
                let person = ctx.row.payload["personId"]
                    .as_i64()
                    .and_then(|i| i32::try_from(i).ok())
                    .ok_or_else(|| TaskError::Failed("person.bad_id".into()))?;
                service::refresh(&ctx.st, person)
                    .await
                    .map(|()| None)
                    .map_err(TaskError::Failed)
            }
            .boxed()
        }),
        lane: |_, _| "refresh-person".to_owned(),
        limit: Limit::One,
        dedupe: person_key,
        priority: band::BACKGROUND,
        dup: Duplicates {
            tick: Dup::Join,
            route: Dup::Join,
            running: Dup::Join,
        },
        on_restart: Restart::Resume,
        internal: true,
        ..Kind::server("RefreshPerson", "library")
    }]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_refresh_is_keyed_by_its_person_in_its_own_lane() {
        let k = &kinds()[0];
        assert_eq!(
            (k.dedupe)(&json!({"personId": 4})),
            Some("refresh-person:4".into())
        );
        assert_eq!((k.lane)("RefreshPerson", &json!({})), "refresh-person");
    }
}
