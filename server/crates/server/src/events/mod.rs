//! SSE hub, event catalogue and activity registry (`docs/spec/events-hub.md`).
pub mod activity;
pub mod event;
mod hub;
mod listen;
mod routes;
pub mod scoped;
mod sse;
pub mod subject;
mod ticket;

pub use event::{Bus, DomainEvent, ExternalId, Num, RawEvent, SseEvent, Subject};
pub(crate) use hub::uuid_v4;
pub use hub::{COMMAND_TTL_MS, Connection, Hub, Identity, Scope, Target};
pub use listen::listen;
pub use routes::{
    __path_activity, __path_event_ticket, __path_events, __path_keepalive, activity, credential,
    event_ticket, events, keepalive, router,
};
pub use ticket::Tickets;
