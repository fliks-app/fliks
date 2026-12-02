//! `GET /api/system/qoe/history` (`qoe.md`): playbacks per hour or day, why they transcode, what
//! optimizing could avoid, and who watches most.
use super::{playbacks::key_of, routes, store::HistoryRow};
use crate::{
    http::{AppError, auth::Authed},
    state::AppState,
};
use axum::{
    Json,
    extract::{Query, State},
};
use chrono::{DateTime, Duration, NaiveDate, Offset, TimeZone, Utc};
use chrono_tz::Tz;
use fliks_domain::{
    acl::{Action, Subject},
    js::iso,
};
use serde_json::{Value, json};
use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    str::FromStr,
};

const TOP_USERS: usize = 10;
/// Groups whose cause lives in the file, so optimizing it can avoid the transcode.
const FORMAT_GROUPS: [&str; 4] = ["subtitles", "video_format", "audio", "container"];

/// The group of an engine transcode reason; a reason the map does not know is `other`.
pub fn group_of(reason: &str) -> &'static str {
    match reason {
        "SubtitleBurnIn" => "subtitles",
        "VideoBitrateNotSupported" | "StreamLimit" | "VideoAbr" | "VideoQualityReduced" => {
            "quality_limit"
        }
        "VideoCodecNotSupported"
        | "VideoCodecTagNotSupported"
        | "VideoProfileNotSupported"
        | "VideoLevelNotSupported"
        | "VideoBitDepthNotSupported"
        | "VideoHdrNotSupported"
        | "VideoResolutionNotSupported"
        | "VideoDolbyVisionP7NotSupported" => "video_format",
        "VideoCrop" | "VideoInterlaced" => "picture",
        "AudioCodecNotSupported"
        | "AudioChannelsNotSupported"
        | "AudioEndsEarly"
        | "AudioFormatMayChange"
        | "AudioStartOffset"
        | "ClientCannotSwitchAudio" => "audio",
        "ContainerNotSupported"
        | "MuxNotSupported"
        | "ClientRequiresHls"
        | "ClientNeedsHlsSubtitles" => "container",
        _ => "other",
    }
}

/// Hourly buckets for 24 h (`true`), daily ones otherwise, and how many.
fn range(v: &str) -> Option<(bool, i64)> {
    match v {
        "24h" => Some((true, 24)),
        "7d" => Some((false, 7)),
        "30d" => Some((false, 30)),
        _ => None,
    }
}

fn midnight(tz: Tz, d: NaiveDate) -> DateTime<Utc> {
    // A zone that skips midnight (a DST gap) starts its day at the first hour that exists.
    (0..3)
        .find_map(|h| tz.from_local_datetime(&d.and_hms_opt(h, 0, 0)?).earliest())
        .map_or_else(
            || Utc.from_utc_datetime(&d.and_hms_opt(0, 0, 0).expect("midnight")),
            |t| t.with_timezone(&Utc),
        )
}

/// Bucket starts, oldest first: whole hours, or midnights of `tz`, ending with the bucket of `now`.
fn starts(now: DateTime<Utc>, tz: Tz, hourly: bool, n: i64) -> Vec<DateTime<Utc>> {
    let local = now.with_timezone(&tz);
    if hourly {
        let off = i64::from(local.offset().fix().local_minus_utc());
        let top = (now.timestamp() + off).div_euclid(3600) * 3600 - off;
        let top = Utc.timestamp_opt(top, 0).single().unwrap_or(now);
        return (0..n).rev().map(|i| top - Duration::hours(i)).collect();
    }
    let today = local.date_naive();
    (0..n)
        .rev()
        .map(|i| midnight(tz, today - Duration::days(i)))
        .collect()
}

#[derive(Default)]
struct Playback {
    started: Option<DateTime<Utc>>,
    seen: Option<DateTime<Utc>>,
    user: Option<i32>,
    /// 0 direct play, 1 remux, 2 transcode.
    rank: Option<u8>,
    reasons: BTreeSet<String>,
    files: BTreeSet<i32>,
    watched_ms: i64,
    title: Option<String>,
}

fn rank_of(method: &str) -> Option<u8> {
    match method {
        "directplay" => Some(0),
        "remux" => Some(1),
        "transcode" => Some(2),
        _ => None,
    }
}

/// One entry per playback (`playbacks::key`): its most demanding session decides.
fn playbacks_of(rows: Vec<HistoryRow>) -> Vec<Playback> {
    let mut by: HashMap<String, Playback> = HashMap::new();
    for r in rows {
        let p = by
            .entry(key_of(r.userId, r.playbackId.as_deref(), &r.sessionId))
            .or_default();
        p.user = p.user.or(r.userId);
        p.started = p
            .started
            .map_or(Some(r.startedAt), |s| Some(s.min(r.startedAt)));
        if p.seen.is_none_or(|s| r.lastSeenAt >= s) {
            p.seen = Some(r.lastSeenAt);
            p.title = r.mediaTitle.clone().or(p.title.take());
        }
        p.rank = p.rank.max(r.playMethod.as_deref().and_then(rank_of));
        p.reasons.extend(
            r.transcodeReasons
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str().map(str::to_owned)),
        );
        p.files.extend(r.mediaFileId);
        p.watched_ms += i64::from(r.watchedMs);
    }
    by.into_values().filter(|p| p.rank.is_some()).collect()
}

fn groups_of(p: &Playback) -> BTreeSet<&'static str> {
    let g: BTreeSet<_> = p.reasons.iter().map(|r| group_of(r)).collect();
    if g.is_empty() {
        BTreeSet::from(["other"])
    } else {
        g
    }
}

pub struct Report {
    pub buckets: Vec<Value>,
    pub reasons: Vec<Value>,
    pub users: Vec<(i32, i64, Option<String>)>,
    pub transcoded: usize,
    /// The files of each transcoded playback that only the file's format explains.
    pub avoidable: Vec<BTreeSet<i32>>,
}

/// Playbacks that started at or after `starts[0]`, counted into the bucket of their start.
fn report(rows: Vec<HistoryRow>, starts: &[DateTime<Utc>]) -> Report {
    let mut counts = vec![[0i64; 3]; starts.len()];
    let mut watched = vec![0i64; starts.len()];
    let mut reasons: BTreeMap<&str, i64> = BTreeMap::new();
    let mut users: HashMap<i32, (i64, DateTime<Utc>, Option<String>)> = HashMap::new();
    let (mut transcoded, mut avoidable) = (0, vec![]);
    for p in playbacks_of(rows) {
        let (Some(at), Some(rank)) = (p.started, p.rank) else {
            continue;
        };
        let i = starts.partition_point(|s| *s <= at);
        if i == 0 {
            continue;
        }
        counts[i - 1][usize::from(rank)] += 1;
        watched[i - 1] += p.watched_ms;
        if let Some(u) = p.user {
            let e = users
                .entry(u)
                .or_insert((0, DateTime::<Utc>::MIN_UTC, None));
            e.0 += p.watched_ms;
            if let Some(seen) = p.seen.filter(|s| *s >= e.1) {
                (e.1, e.2) = (seen, p.title.clone());
            }
        }
        if rank == 2 {
            transcoded += 1;
            let g = groups_of(&p);
            for name in &g {
                *reasons.entry(name).or_default() += 1;
            }
            if g.iter().all(|n| FORMAT_GROUPS.contains(n)) {
                avoidable.push(p.files.clone());
            }
        }
    }
    let mut reasons: Vec<_> = reasons.into_iter().collect();
    reasons.sort_by_key(|(g, n)| (std::cmp::Reverse(*n), *g));
    let mut users: Vec<_> = users
        .into_iter()
        .map(|(u, (ms, _, title))| (u, ms, title))
        .collect();
    users.sort_by_key(|(u, ms, _)| (std::cmp::Reverse(*ms), *u));
    users.truncate(TOP_USERS);
    Report {
        buckets: starts
            .iter()
            .zip(counts.iter().zip(&watched))
            .map(|(s, (c, w))| {
                json!({"start": iso(*s), "directPlay": c[0], "remux": c[1], "transcode": c[2], "watchedMs": w})
            })
            .collect(),
        reasons: reasons
            .into_iter()
            .map(|(group, count)| json!({"group": group, "count": count}))
            .collect(),
        users,
        transcoded,
        avoidable,
    }
}

/// `None` when no library has an optimize profile; else the files of `ids` its selection would optimize.
async fn optimizable(st: &AppState, ids: &BTreeSet<i32>) -> sqlx::Result<Option<BTreeSet<i32>>> {
    let on: bool = sqlx::query_scalar(
        r#"SELECT EXISTS (SELECT 1 FROM libraries WHERE "optimizeProfileId" IS NOT NULL)"#,
    )
    .fetch_one(&st.db)
    .await?;
    if !on {
        return Ok(None);
    }
    let ids: Vec<i32> = ids.iter().copied().collect();
    let of: Vec<(i32, i32)> = sqlx::query_as(
        r#"SELECT m."libraryId", mf.id FROM media_files mf JOIN media m ON m.id = mf."mediaId"
           WHERE mf.id = ANY($1)"#,
    )
    .bind(&ids)
    .fetch_all(&st.db)
    .await?;
    let mut by_library: BTreeMap<i32, Vec<i32>> = BTreeMap::new();
    for (library, file) in of {
        by_library.entry(library).or_default().push(file);
    }
    let mut accepted = BTreeSet::new();
    for (library, files) in by_library {
        if let Some(ctx) = crate::queue::enqueue::context(st, library).await? {
            accepted
                .extend(crate::optimize::select::accepted(&st.db, library, &files, &ctx).await?);
        }
    }
    Ok(Some(accepted))
}

/// Percent of the transcodes optimizing would fix, one decimal.
fn share_pct(fixable: usize, transcoded: usize) -> f64 {
    if transcoded == 0 {
        return 0.0;
    }
    (fixable as f64 / transcoded as f64 * 1000.0).round() / 10.0
}

/// Transcoded playbacks whose files are all among the ones optimizing would accept.
fn fixable(avoidable: &[BTreeSet<i32>], accepted: &BTreeSet<i32>) -> usize {
    avoidable
        .iter()
        .filter(|f| !f.is_empty() && f.is_subset(accepted))
        .count()
}

#[utoipa::path(get, path = "/api/system/qoe/history", responses((status = 200), (status = 400)))]
pub async fn history(
    State(st): State<AppState>,
    a: Authed,
    Query(q): Query<Vec<(String, String)>>,
) -> Result<Json<Value>, AppError> {
    a.require(Action::Read, Subject::Settings)?;
    let (hourly, wanted) = range(routes::scalar(&q, "range").unwrap_or("7d"))
        .ok_or_else(|| AppError::bad_request("range must be 24h, 7d or 30d"))?;
    let tz = routes::scalar(&q, "tz")
        .and_then(|t| Tz::from_str(t).ok())
        .unwrap_or(Tz::UTC);
    let retention = super::retention_days(&st.db).await;
    let n = if hourly {
        wanted.min((retention * 24.0).floor() as i64).max(1)
    } else {
        wanted.min(retention.floor() as i64).max(1)
    };
    let starts = starts(Utc::now(), tz, hourly, n);
    let rows = super::store::history_rows(&st.db, starts[0] - Duration::days(1)).await?;
    let r = report(rows, &starts);
    let names =
        crate::tasks::store::user_names(&st.db, &r.users.iter().map(|u| u.0).collect::<Vec<_>>())
            .await?;
    let users: Vec<Value> = r
        .users
        .iter()
        .filter_map(|(id, ms, title)| {
            let name = names.get(id)?;
            let mut u = json!({"userId": id, "name": name, "watchedMs": ms});
            if let Some(t) = title {
                u["lastTitle"] = json!(t);
            }
            Some(u)
        })
        .collect();
    let mut out = json!({
        "collecting": st.qoe.enabled(),
        "buckets": r.buckets,
        "reasons": r.reasons,
        "users": users,
    });
    let wanted: BTreeSet<i32> = r.avoidable.iter().flatten().copied().collect();
    if let Some(accepted) = optimizable(&st, &wanted).await? {
        let share = share_pct(fixable(&r.avoidable, &accepted), r.transcoded);
        out["optimizable"] = json!({"files": accepted.len(), "sharePct": share});
    }
    Ok(Json(out))
}

#[cfg(test)]
mod tests;
