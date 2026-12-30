//! In-process limiter of failed logins per (client network, username) and per client address.
use crate::sync::MutexExt;
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const MAX_FAILS: u32 = 5;
const WINDOW: Duration = Duration::from_secs(15 * 60);
const MAX_KEYS: usize = 10_000;
const MAX_LOCKED: usize = MAX_KEYS / 10 * 9;
/// Attempts per address across every username: a household behind one NAT stays well under it.
const ADDRESS_MAX: u32 = 30;

type Key = (String, String);

#[derive(Default)]
pub struct LoginThrottle {
    fails: Mutex<HashMap<Key, Entry>>,
}

#[derive(Clone, Copy)]
struct Entry {
    count: u32,
    since: Instant,
    max: u32,
}

/// An IPv6 client owns a whole /64, so it is keyed by that prefix.
pub fn net(ip: Option<IpAddr>) -> String {
    match ip.map(|a| a.to_canonical()) {
        Some(IpAddr::V6(v6)) => {
            format!(
                "{}/64",
                std::net::Ipv6Addr::from(u128::from(v6) & (!0u128 << 64))
            )
        }
        Some(v4) => v4.to_string(),
        None => String::new(),
    }
}

fn key(ip: Option<IpAddr>, username: &str) -> Key {
    (net(ip), username.to_lowercase())
}

/// The address bucket: an empty username never reaches the throttle, so it cannot collide with a
/// pair. An IPv6 holder of a /48 owns 65 536 /64s, so the budget keys on the /48.
fn address_key(ip: Option<IpAddr>) -> Key {
    let net = match ip.map(|a| a.to_canonical()) {
        Some(IpAddr::V6(v6)) => format!(
            "{}/48",
            std::net::Ipv6Addr::from(u128::from(v6) & (!0u128 << 80))
        ),
        other => net(other),
    };
    (net, String::new())
}

impl LoginThrottle {
    /// Counts an attempt and says whether it may run: check and count are one locked step, so a
    /// burst cannot pass the limit together. A success calls `clear`. The address budget counts
    /// the same attempt across every username.
    pub fn attempt(&self, ip: Option<IpAddr>, username: &str) -> bool {
        let mut m = self.fails.lock_clean();
        if !Self::bump(&mut m, address_key(ip), ADDRESS_MAX) {
            return false;
        }
        let ok = Self::bump(&mut m, key(ip, username), MAX_FAILS);
        if !ok {
            Self::give_back(&mut m, &address_key(ip));
        }
        ok
    }

    /// `attempt` for a key that is its own per-network limit (no username to spray): it never
    /// counts in the address budget. Its success calls `forget`.
    pub fn attempt_with(&self, ip: Option<IpAddr>, username: &str, max: u32) -> bool {
        Self::bump(&mut self.fails.lock_clean(), key(ip, username), max)
    }

    /// Counts one use of `who` against `max` per window, with no address budget: for a limit per
    /// account rather than per client.
    pub fn attempt_key(&self, who: &str, max: u32) -> bool {
        Self::bump(
            &mut self.fails.lock_clean(),
            (String::new(), who.into()),
            max,
        )
    }

    fn bump(m: &mut HashMap<Key, Entry>, k: Key, max: u32) -> bool {
        if !m.contains_key(&k) && m.len() >= MAX_KEYS {
            m.retain(|_, e| e.since.elapsed() < WINDOW);
            if m.len() >= MAX_KEYS {
                Self::evict(m);
            }
        }
        let new = Entry {
            count: 0,
            since: Instant::now(),
            max,
        };
        let e = m.entry(k).or_insert(new);
        if e.since.elapsed() >= WINDOW {
            *e = new;
        }
        e.max = max;
        if e.count >= max {
            return false;
        }
        e.count += 1;
        true
    }

    /// Drops the oldest key under its limit; once `MAX_LOCKED` are at theirs, the oldest of those,
    /// so new keys are still counted and nobody is refused for lack of room.
    fn evict(m: &mut HashMap<Key, Entry>) {
        let locked = |e: &Entry| e.count >= e.max;
        let drop_locked = m.values().filter(|e| locked(e)).count() >= MAX_LOCKED;
        let victim = m
            .iter()
            .min_by_key(|(_, e)| (locked(e) != drop_locked, e.since))
            .map(|(k, _)| k.clone());
        if let Some(victim) = victim {
            m.remove(&victim);
        }
    }

    fn give_back(m: &mut HashMap<Key, Entry>, k: &Key) {
        if let Some(e) = m.get_mut(k) {
            e.count = e.count.saturating_sub(1);
        }
    }

    /// Whether the pair has used up `max` failures in the window, without counting anything.
    pub fn blocked(&self, ip: Option<IpAddr>, username: &str, max: u32) -> bool {
        self.fails
            .lock_clean()
            .get(&key(ip, username))
            .is_some_and(|e| e.count >= max && e.since.elapsed() < WINDOW)
    }

    /// Counts one failure of a pair that `blocked` refuses at `max`.
    pub fn fail(&self, ip: Option<IpAddr>, username: &str, max: u32) {
        Self::bump(&mut self.fails.lock_clean(), key(ip, username), max);
    }

    /// Gives back one attempt that turned out not to be a failure; unlike `clear` it cannot reset
    /// a counter an attacker fed with failures.
    pub fn refund(&self, ip: Option<IpAddr>, username: &str) {
        let mut m = self.fails.lock_clean();
        Self::give_back(&mut m, &key(ip, username));
        Self::give_back(&mut m, &address_key(ip));
    }

    /// `refund` for an `attempt_key` use.
    pub fn refund_key(&self, who: &str) {
        Self::give_back(&mut self.fails.lock_clean(), &(String::new(), who.into()));
    }

    /// A success of an `attempt_with` key: the pair is forgotten.
    pub fn forget(&self, ip: Option<IpAddr>, username: &str) {
        self.fails.lock_clean().remove(&key(ip, username));
    }

    /// A success of an `attempt`: the pair is forgotten and every attempt it counted leaves the address budget,
    /// which no success can reset beyond its own pair.
    pub fn clear(&self, ip: Option<IpAddr>, username: &str) {
        let mut m = self.fails.lock_clean();
        if let Some(gone) = m.remove(&key(ip, username))
            && let Some(e) = m.get_mut(&address_key(ip))
        {
            e.count = e.count.saturating_sub(gone.count);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ip(s: &str) -> Option<IpAddr> {
        Some(s.parse().unwrap())
    }

    #[test]
    fn five_attempts_then_blocked_for_that_pair_only_until_a_success_clears_it() {
        let t = LoginThrottle::default();
        for _ in 0..MAX_FAILS {
            assert!(t.attempt(ip("1.1.1.1"), "Bob"));
        }
        assert!(!t.attempt(ip("1.1.1.1"), "bob"), "usernames fold case");
        assert!(t.attempt(ip("2.2.2.2"), "bob"));
        assert!(t.attempt(ip("1.1.1.1"), "alice"));
        t.clear(ip("1.1.1.1"), "bob");
        assert!(t.attempt(ip("1.1.1.1"), "bob"));
    }

    #[test]
    fn a_refund_gives_back_one_attempt_and_never_resets_the_rest() {
        let t = LoginThrottle::default();
        for _ in 0..MAX_FAILS {
            assert!(t.attempt(ip("1.1.1.1"), "bob"));
        }
        t.refund(ip("1.1.1.1"), "bob");
        assert!(t.attempt(ip("1.1.1.1"), "bob"));
        assert!(
            !t.attempt(ip("1.1.1.1"), "bob"),
            "four failures stayed counted"
        );
    }

    #[test]
    fn blocked_reads_without_counting_and_fail_counts() {
        let t = LoginThrottle::default();
        for _ in 0..100 {
            assert!(!t.blocked(ip("1.1.1.1"), "bob", 3));
        }
        for _ in 0..3 {
            t.fail(ip("1.1.1.1"), "Bob", 3);
        }
        assert!(t.blocked(ip("1.1.1.1"), "bob", 3));
        assert!(!t.blocked(ip("1.1.1.1"), "alice", 3));
        assert!(!t.blocked(ip("2.2.2.2"), "bob", 3));
    }

    #[test]
    fn an_ipv6_client_is_keyed_by_its_64() {
        let t = LoginThrottle::default();
        for _ in 0..MAX_FAILS {
            assert!(t.attempt(ip("2001:db8:1:2::1"), "bob"));
        }
        assert!(!t.attempt(ip("2001:db8:1:2:ffff::9"), "bob"));
        assert!(t.attempt(ip("2001:db8:1:3::1"), "bob"));
    }

    #[test]
    fn an_expired_window_starts_over() {
        let t = LoginThrottle::default();
        let old = Instant::now()
            .checked_sub(WINDOW + Duration::from_secs(1))
            .unwrap();
        t.fails.lock_clean().insert(
            key(ip("1.1.1.1"), "bob"),
            Entry {
                count: MAX_FAILS,
                since: old,
                max: MAX_FAILS,
            },
        );
        assert!(t.attempt(ip("1.1.1.1"), "bob"));
    }

    #[test]
    fn a_flood_of_new_keys_does_not_free_a_locked_one() {
        let t = LoginThrottle::default();
        for _ in 0..MAX_FAILS {
            t.attempt(ip("1.1.1.1"), "victim");
        }
        for i in 0..MAX_KEYS + 50 {
            t.fail(ip("9.9.9.9"), &format!("u{i}"), MAX_FAILS);
        }
        assert!(!t.attempt(ip("1.1.1.1"), "victim"));
        assert!(t.fails.lock_clean().len() <= MAX_KEYS);
    }

    #[test]
    fn a_flood_of_addresses_does_not_reset_a_spent_total() {
        let t = LoginThrottle::default();
        for _ in 0..10 {
            assert!(t.attempt_key("total", 10));
        }
        for i in 0..=MAX_KEYS as u32 {
            for _ in 0..11 {
                t.fail(Some(IpAddr::V4(i.into())), "bob", 60);
            }
        }
        assert!(!t.attempt_key("total", 10));
    }

    #[test]
    fn a_map_full_of_locked_keys_stays_bounded_and_still_counts_new_ones() {
        let t = LoginThrottle::default();
        for i in 0..MAX_KEYS + 50 {
            t.fail(ip("9.9.9.9"), &format!("u{i}"), 1);
        }
        for _ in 0..MAX_FAILS {
            assert!(t.attempt(ip("1.1.1.1"), "alice"));
            assert!(t.attempt(ip("2.2.2.2"), "bob"));
        }
        assert!(!t.attempt(ip("1.1.1.1"), "alice"));
        assert!(!t.attempt(ip("2.2.2.2"), "bob"));
        assert!(t.fails.lock_clean().len() <= MAX_KEYS);
    }

    #[test]
    fn the_address_budget_spans_usernames_and_no_success_resets_it() {
        let t = LoginThrottle::default();
        for i in 0..ADDRESS_MAX {
            assert!(t.attempt(ip("1.1.1.1"), &format!("u{i}")), "{i}");
        }
        assert!(!t.attempt(ip("1.1.1.1"), "another"));
        assert!(t.attempt(ip("2.2.2.2"), "another"));
        t.clear(ip("1.1.1.1"), "u0");
        assert!(
            t.attempt(ip("1.1.1.1"), "mine"),
            "a success frees only its own pair"
        );
        assert!(!t.attempt(ip("1.1.1.1"), "again"));
    }

    #[test]
    fn a_per_network_key_never_counts_in_the_address_budget() {
        let t = LoginThrottle::default();
        for i in 0..ADDRESS_MAX * 2 {
            assert!(
                t.attempt_with(ip("1.1.1.1"), "oidc:", ADDRESS_MAX * 3),
                "{i}"
            );
        }
        assert!(t.attempt(ip("1.1.1.1"), "bob"), "the budget is untouched");
        t.forget(ip("1.1.1.1"), "oidc:");
        assert!(t.attempt_with(ip("1.1.1.1"), "oidc:", 1));
    }

    #[test]
    fn a_success_gives_back_every_attempt_its_pair_counted() {
        let t = LoginThrottle::default();
        for _ in 0..MAX_FAILS {
            assert!(t.attempt(ip("1.1.1.1"), "alice"));
        }
        t.clear(ip("1.1.1.1"), "alice");
        for i in 0..ADDRESS_MAX {
            assert!(t.attempt(ip("1.1.1.1"), &format!("u{i}")), "{i}");
        }
    }

    #[test]
    fn the_address_budget_of_an_ipv6_client_is_its_48() {
        let t = LoginThrottle::default();
        for i in 0..ADDRESS_MAX {
            assert!(t.attempt(ip(&format!("2001:db8:1:{i:x}::1")), "bob"));
        }
        assert!(!t.attempt(ip("2001:db8:1:ffff::1"), "alice"));
        assert!(t.attempt(ip("2001:db8:2::1"), "alice"));
    }
}
