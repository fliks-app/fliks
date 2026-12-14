//! One sing request per song and singer (`docs/spec/karaoke.md` rule 44).
use super::{Dup, Duplicates, Exemption, Kind, Limit, Restart};
use crate::{karaoke::requests, tasks::model::band};
use futures_util::FutureExt;

pub fn kinds() -> Vec<Kind> {
    vec![Kind {
        body: Some(|ctx| requests::body(ctx).boxed()),
        lane: |_, _| "karaoke-request".to_owned(),
        // ponytail: one lane cap for every user; the per-user cap of rule 47 bounds each
        limit: Limit::N(32),
        dedupe: requests::dedupe_key,
        priority: band::USER,
        exemption: Exemption::Always,
        cooperative: true,
        dup: Duplicates {
            tick: Dup::Join,
            route: Dup::Join,
            running: Dup::Join,
        },
        merge: |old, _| old.clone(),
        on_restart: Restart::Resume,
        on_end: Some(|st, ended| async move { requests::ended(&st, &ended).await }.boxed()),
        ..Kind::server(requests::KIND, "karaoke")
    }]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_request_is_keyed_by_singer_party_and_song() {
        let k = &kinds()[0];
        let song = json!({"userId": 3, "partyId": 7, "source": {"itemId": 9}});
        assert_eq!((k.dedupe)(&song).as_deref(), Some("karaoke-request:3:7:9"));
        let hit =
            json!({"userId": 3, "partyId": null, "source": {"provider": "p", "externalId": "e"}});
        assert_eq!((k.dedupe)(&hit).as_deref(), Some("karaoke-request:3:0:p:e"));
        assert_eq!((k.lane)(requests::KIND, &json!({})), "karaoke-request");
        assert!(k.stoppable && !k.pausable && !k.internal && k.cooperative);
    }
}
