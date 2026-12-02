//! The in-process claim set: plugin jobs, calls and imports, and the exclusive restore claim.
use crate::sync::MutexExt;
use std::{
    collections::HashSet,
    sync::{Arc, Mutex},
};
use tokio::sync::Notify;

/// Names of the work running in this process under a claim.
#[derive(Default)]
pub struct Claims {
    set: Mutex<HashSet<String>>,
    released: Notify,
}

/// Holds a name in `Claims` until dropped.
pub struct Claim {
    set: Arc<Claims>,
    name: String,
}

/// The claim a restore holds: it excludes every other claim, and is refused while any is held.
pub const RESTORE: &str = "Restore";

impl Claims {
    /// A restore holds its claim: nothing new may start (the one fact the restore gate reads).
    pub fn is_restoring(&self) -> bool {
        self.set.lock_clean().contains(RESTORE)
    }

    /// The names running under `prefix`, with the prefix stripped.
    pub fn running_under(&self, prefix: &str) -> Vec<String> {
        let set = self.set.lock_clean();
        set.iter()
            .filter_map(|n| n.strip_prefix(prefix).map(str::to_owned))
            .collect()
    }

    /// Wakes when a claim is released.
    pub async fn released(&self) {
        self.released.notified().await;
    }

    pub fn claim(self: &Arc<Self>, name: &str) -> Option<Claim> {
        let mut set = self.set.lock_clean();
        let free = if name == RESTORE {
            set.is_empty()
        } else {
            !set.contains(RESTORE)
        };
        let fresh = free && set.insert(name.to_owned());
        fresh.then(|| Claim {
            set: self.clone(),
            name: name.to_owned(),
        })
    }
}

impl Drop for Claim {
    fn drop(&mut self) {
        self.set.set.lock_clean().remove(&self.name);
        self.set.released.notify_one();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_is_claimed_once_until_released() {
        let r = Arc::new(Claims::default());
        let a = r.claim("Backup").unwrap();
        assert!(r.claim("Backup").is_none());
        assert!(r.claim("RescanAll").is_some());
        drop(a);
        assert!(r.claim("Backup").is_some());
    }

    #[test]
    fn a_restore_excludes_every_claim_and_is_refused_while_one_is_held() {
        let r = Arc::new(Claims::default());
        let held = r.claim("Backup").unwrap();
        assert!(r.claim(RESTORE).is_none());
        drop(held);
        let restore = r.claim(RESTORE).unwrap();
        assert!(r.claim(RESTORE).is_none() && r.claim("Backup").is_none());
        drop(restore);
        assert!(r.claim("Backup").is_some());
    }
}
