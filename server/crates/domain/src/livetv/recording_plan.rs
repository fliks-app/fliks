//! Which recording runs when, and which cannot (`livetv-recordings.md`): pure and never stored.
use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use std::collections::{HashMap, HashSet};

/// An active recording as the planner sees it: programme times and the padding asked for.
#[derive(Debug, Clone)]
pub struct Airing {
    pub id: i32,
    /// Recordings of one channel share a connection.
    pub channel: i32,
    /// Sources the channel can use now; empty when it or they are disabled.
    pub sources: Vec<i32>,
    pub starts: DateTime<Utc>,
    pub ends: DateTime<Utc>,
    pub pad_before: Duration,
    pub pad_after: Duration,
    pub running: bool,
    pub created: DateTime<Utc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Ok,
    Trimmed,
    Conflict,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Slot {
    pub status: Status,
    pub starts: DateTime<Utc>,
    pub ends: DateTime<Utc>,
    /// The source it is planned on, `None` in conflict.
    pub source: Option<i32>,
    /// The recordings that trim or refuse it.
    pub with: Vec<i32>,
}

struct Placed {
    id: i32,
    channel: i32,
    /// Programme time, which never yields.
    from: DateTime<Utc>,
    to: DateTime<Utc>,
    start: DateTime<Utc>,
    end: DateTime<Utc>,
}

/// Running ones first, then by start and creation. `limits` holds each limited source; `grace` is the
/// release time of a provider connection.
pub fn plan(
    airings: &[Airing],
    limits: &HashMap<i32, i32>,
    grace: Duration,
    now: DateTime<Utc>,
) -> HashMap<i32, Slot> {
    let mut order: Vec<&Airing> = airings.iter().collect();
    order.sort_by_key(|a| (!a.running, a.starts, a.created, a.id));
    // ponytail: greedy on tracks, no reshuffle across sources; a matching if two sources ever thrash.
    let mut tracks: HashMap<i32, Vec<Vec<Placed>>> = HashMap::new();
    let mut slots = HashMap::new();
    for a in order {
        let from = if a.running {
            a.starts
        } else {
            a.starts.max(now).min(a.ends)
        };
        let mut start = a.starts - a.pad_before;
        if !a.running {
            start = start.max(now).min(from);
        }
        let row = Placed {
            id: a.id,
            channel: a.channel,
            from,
            to: a.ends,
            start,
            end: a.ends + a.pad_after,
        };
        let mut blockers = HashSet::new();
        let mut best: Option<(u8, i32, usize)> = None;
        for &source in &a.sources {
            let on = tracks.entry(source).or_default();
            let limit = limits.get(&source).copied().filter(|l| *l > 0);
            let open = limit.map_or(on.len() + 1, |l| (on.len() + 1).min(l as usize));
            for t in 0..open {
                let track = on.get(t).map_or(&[][..], Vec::as_slice);
                let other = || track.iter().filter(|q| q.channel != row.channel);
                let overlapping: Vec<i32> = other()
                    .filter(|q| row.from < q.to && q.from < row.to)
                    .map(|q| q.id)
                    .collect();
                if !overlapping.is_empty() {
                    blockers.extend(overlapping);
                    continue;
                }
                let shares = track
                    .iter()
                    .any(|q| q.channel == row.channel && row.start < q.end && q.start < row.end);
                let trims = other().any(|q| row.start < q.end + grace && q.start < row.end + grace);
                let score = if shares { 0 } else { 1 + u8::from(trims) };
                if best.is_none_or(|(s, ..)| score < s) {
                    best = Some((score, source, t));
                }
            }
        }
        let Some((_, source, t)) = best else {
            let mut with: Vec<i32> = blockers.into_iter().collect();
            with.sort_unstable();
            slots.insert(
                a.id,
                Slot {
                    status: Status::Conflict,
                    starts: row.start,
                    ends: row.end,
                    source: None,
                    with,
                },
            );
            continue;
        };
        let on = tracks.entry(source).or_default();
        if t == on.len() {
            on.push(vec![]);
        }
        on[t].push(row);
    }
    let nominal: HashMap<i32, &Airing> = airings.iter().map(|a| (a.id, a)).collect();
    for (source, on) in tracks {
        for mut track in on {
            track.sort_by_key(|p| (p.from, p.id));
            let with = settle(&mut track, grace);
            for p in track {
                let a = nominal[&p.id];
                let whole = p.start == a.starts - a.pad_before && p.end == a.ends + a.pad_after;
                slots.insert(
                    p.id,
                    Slot {
                        status: if whole { Status::Ok } else { Status::Trimmed },
                        starts: p.start,
                        ends: p.end,
                        source: Some(source),
                        with: with.get(&p.id).cloned().unwrap_or_default(),
                    },
                );
            }
        }
    }
    slots
}

/// Makes room between channels of one track: the earlier end padding yields first, then the later start.
fn settle(track: &mut [Placed], grace: Duration) -> HashMap<i32, Vec<i32>> {
    let mut with: HashMap<i32, Vec<i32>> = HashMap::new();
    for j in 1..track.len() {
        let (earlier, later) = track.split_at_mut(j);
        let b = &mut later[0];
        for a in earlier.iter_mut().filter(|a| a.channel != b.channel) {
            if a.end + grace <= b.start {
                continue;
            }
            a.end = a.end.min(a.to.max(b.start - grace));
            b.start = b.start.max(a.end + grace);
            with.entry(a.id).or_default().push(b.id);
            with.entry(b.id).or_default().push(a.id);
        }
    }
    with
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::TimeZone;

    fn at(h: u32, m: u32) -> DateTime<Utc> {
        Utc.with_ymd_and_hms(2026, 3, 2, h, m, 0).unwrap()
    }

    fn airing(id: i32, channel: i32, sources: &[i32], from: (u32, u32), to: (u32, u32)) -> Airing {
        Airing {
            id,
            channel,
            sources: sources.to_vec(),
            starts: at(from.0, from.1),
            ends: at(to.0, to.1),
            pad_before: Duration::minutes(2),
            pad_after: Duration::minutes(5),
            running: false,
            created: at(0, id as u32),
        }
    }

    fn planned(airings: &[Airing], limits: &[(i32, i32)]) -> HashMap<i32, Slot> {
        plan(
            airings,
            &limits.iter().copied().collect(),
            Duration::seconds(15),
            at(1, 0),
        )
    }

    #[test]
    fn one_tuner_two_channels_at_once_is_a_conflict() {
        let p = planned(
            &[
                airing(1, 10, &[1], (20, 0), (21, 0)),
                airing(2, 11, &[1], (20, 30), (21, 30)),
            ],
            &[(1, 1)],
        );
        assert_eq!(p[&1].status, Status::Ok);
        assert_eq!(
            (p[&2].status, p[&2].with.clone()),
            (Status::Conflict, vec![1])
        );
    }

    #[test]
    fn back_to_back_on_one_channel_is_untouched() {
        let p = planned(
            &[
                airing(1, 10, &[1], (20, 0), (21, 0)),
                airing(2, 10, &[1], (21, 0), (22, 0)),
            ],
            &[(1, 1)],
        );
        assert_eq!((p[&1].status, p[&2].status), (Status::Ok, Status::Ok));
        assert_eq!(p[&2].starts, at(20, 58));
    }

    #[test]
    fn back_to_back_on_two_channels_leaves_the_grace() {
        let p = planned(
            &[
                airing(1, 10, &[1], (20, 0), (21, 0)),
                airing(2, 11, &[1], (21, 0), (22, 0)),
            ],
            &[(1, 1)],
        );
        assert_eq!(p[&1].ends, at(21, 0));
        assert_eq!(p[&2].starts, at(21, 0) + Duration::seconds(15));
        assert_eq!(
            (p[&1].status, p[&2].status),
            (Status::Trimmed, Status::Trimmed)
        );
    }

    #[test]
    fn a_gap_takes_the_grace_from_the_end_padding_only() {
        let p = planned(
            &[
                airing(1, 10, &[1], (20, 0), (21, 0)),
                airing(2, 11, &[1], (21, 4), (22, 0)),
            ],
            &[(1, 1)],
        );
        assert_eq!(p[&1].ends, at(21, 2) - Duration::seconds(15));
        assert_eq!((p[&2].status, p[&2].starts), (Status::Ok, at(21, 2)));
    }

    #[test]
    fn two_sources_or_no_limit_hold_two_channels() {
        let rows = [
            airing(1, 10, &[1, 2], (20, 0), (21, 0)),
            airing(2, 11, &[1, 2], (20, 0), (21, 0)),
        ];
        for limits in [&[(1, 1), (2, 1)][..], &[(1, 0)][..]] {
            let p = planned(&rows, limits);
            assert_eq!((p[&1].status, p[&2].status), (Status::Ok, Status::Ok));
        }
        assert_ne!(
            planned(&rows, &[(1, 1), (2, 1)])[&1].source,
            planned(&rows, &[(1, 1), (2, 1)])[&2].source
        );
    }

    #[test]
    fn a_running_one_is_kept() {
        let mut late = airing(2, 11, &[1], (20, 30), (21, 30));
        late.running = true;
        let p = planned(&[airing(1, 10, &[1], (20, 0), (21, 0)), late], &[(1, 1)]);
        assert_eq!((p[&1].status, p[&2].status), (Status::Conflict, Status::Ok));
    }

    #[test]
    fn a_disabled_channel_is_a_conflict() {
        let p = planned(&[airing(1, 10, &[], (20, 0), (21, 0))], &[]);
        assert_eq!((p[&1].status, p[&1].source), (Status::Conflict, None));
    }
}
