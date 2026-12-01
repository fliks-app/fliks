//! Mailing a book to an e-reader (`docs/spec/email-devices.md`).
use crate::{
    email,
    tasks::{
        kinds::{Exemption, Kind, Restart},
        model::band,
    },
};
use futures_util::FutureExt;
use serde_json::Value;

fn send_key(p: &Value) -> Option<String> {
    Some(format!("send:{}", p["sendId"].as_i64()?))
}

pub fn kinds() -> Vec<Kind> {
    vec![Kind {
        body: Some(|ctx| email::send_body(ctx).boxed()),
        lane: |_, _| "email".to_owned(),
        dedupe: send_key,
        priority: band::USER,
        exemption: Exemption::WhenManual,
        // A restart may land after the server accepted the mail.
        on_restart: Restart::Fail,
        legacy_producer: false,
        ..Kind::server("BookSend", "library", "tasks.kind.BookSend")
    }]
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_send_is_keyed_by_its_row_in_the_email_lane() {
        let k = &kinds()[0];
        assert_eq!((k.dedupe)(&json!({"sendId": 7})), Some("send:7".into()));
        assert_eq!((k.lane)("BookSend", &json!({})), "email");
        assert_eq!(k.limit.cap(), 1);
    }
}
