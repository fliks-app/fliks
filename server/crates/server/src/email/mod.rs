//! Outgoing mail (`docs/spec/email-devices.md`): the admin's SMTP settings or Gmail
//! account, `send_text`, per-user e-mail
//! devices and "Send to…".
mod config;
mod devices;
mod google;
mod message;
mod send;
mod sender;

use crate::state::AppState;
use axum::{
    Router,
    routing::{get, post, put},
};

pub use config::{KEYS as SETTING_KEYS, validate as validate_setting};
pub use devices::*;
pub use google::*;
pub use send::*;
pub use sender::enabled;

pub fn router() -> Router<AppState> {
    Router::new()
        .route(
            "/api/email-devices",
            get(devices::list).post(devices::create),
        )
        .route(
            "/api/email-devices/{id}",
            put(devices::update).delete(devices::remove),
        )
        .route("/api/email-devices/{id}/send", post(send::send))
        .route("/api/book-sends", get(send::recent))
        .route("/api/email/test", post(send::test_send))
        .route(
            "/api/email/account",
            get(google::account).delete(google::disconnect),
        )
        .route("/api/email/account/connect", post(google::connect))
        .route("/api/email/account/finish", post(google::finish))
}
