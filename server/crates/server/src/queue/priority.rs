//! The scale of `jobs.priority` every producer writes (the highest leases first).

/// A user's own request.
pub const USER: i32 = 2;
/// The programme of a party.
pub const PROGRAMME: i32 = 1;
/// The optimizer's own queueing and a caller that names none.
pub const NORMAL: i32 = 0;
/// Unattended passes.
pub const BACKGROUND: i32 = -1;
/// Below optimizations: a verification only reads.
pub const VERIFY: i32 = -10;
/// From this priority up someone waits for the job: it never queues behind an unattended slot.
pub const ATTENDED: i32 = PROGRAMME;
