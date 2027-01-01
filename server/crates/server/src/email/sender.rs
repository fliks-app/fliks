//! The one door every mail leaves by: the connected Gmail account if there is one, else SMTP.
use super::{
    config::{self, Failure, Sent, Smtp},
    google,
};
use crate::state::AppState;
use lettre::{address::Envelope, message::Mailbox};

pub enum Sender {
    Smtp(Smtp),
    Gmail(Mailbox),
}

/// `None` when the server cannot send mail. A Gmail account to reconnect does not fall back to SMTP.
pub async fn sender(st: &AppState) -> sqlx::Result<Option<Sender>> {
    match google::from(st).await? {
        Some(from) => Ok(from.map(Sender::Gmail)),
        None => Ok(config::load(&st.db).await?.map(Sender::Smtp)),
    }
}

/// Whether the server can send mail.
pub async fn enabled(st: &AppState) -> sqlx::Result<bool> {
    Ok(sender(st).await?.is_some())
}

impl Sender {
    pub fn from(&self) -> &Mailbox {
        match self {
            Self::Smtp(s) => &s.from,
            Self::Gmail(from) => from,
        }
    }

    pub fn max_bytes(&self) -> u64 {
        match self {
            Self::Smtp(s) => s.max_bytes,
            Self::Gmail(_) => google::MAX_BYTES,
        }
    }

    pub async fn send(
        &self,
        st: &AppState,
        envelope: &Envelope,
        raw: Vec<u8>,
    ) -> Result<Sent, Failure> {
        match self {
            Self::Smtp(s) => s.send(envelope, &raw).await,
            Self::Gmail(_) => st.google.send(st, raw).await,
        }
    }
}
