//! Watch party (`docs/spec/watch-party.md`): routes, the in-memory registry and its tick.
mod cover;
mod db;
mod dto;
mod karaoke_ws;
mod programme;
mod proposals;
mod queue;
mod registry;
mod routes;

pub use cover::{DIR as COVER_DIR, owned_uploads};
pub use dto::parse_ice_servers;
pub use karaoke_ws::{__path_karaoke_ws, Relay, karaoke_ws};
pub use programme::{
    __path_add_items, __path_remove_item, Gate, add_for, add_items, assert_member, audience,
    check_add, is_host, remove_for, remove_item, upcoming_by, upcoming_items, vet_for,
};
pub use proposals::*;
pub use registry::{
    Parties, boot, clear_files, end_owned, end_playing, end_playing_items, hold, persist_positions,
    spawn, sweep, tick,
};
pub use routes::*;
