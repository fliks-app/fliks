use super::*;
use serde_json::json;

fn utc(s: &str) -> DateTime<Utc> {
    s.parse().unwrap()
}

#[test]
fn every_engine_reason_has_a_group_and_an_unknown_one_is_other() {
    let all = [
        ("SubtitleBurnIn", "subtitles"),
        ("VideoBitrateNotSupported", "quality_limit"),
        ("StreamLimit", "quality_limit"),
        ("VideoAbr", "quality_limit"),
        ("VideoQualityReduced", "quality_limit"),
        ("VideoCodecNotSupported", "video_format"),
        ("VideoCodecTagNotSupported", "video_format"),
        ("VideoProfileNotSupported", "video_format"),
        ("VideoLevelNotSupported", "video_format"),
        ("VideoBitDepthNotSupported", "video_format"),
        ("VideoHdrNotSupported", "video_format"),
        ("VideoResolutionNotSupported", "video_format"),
        ("VideoDolbyVisionP7NotSupported", "video_format"),
        ("VideoCrop", "picture"),
        ("VideoInterlaced", "picture"),
        ("AudioCodecNotSupported", "audio"),
        ("AudioChannelsNotSupported", "audio"),
        ("AudioEndsEarly", "audio"),
        ("AudioFormatMayChange", "audio"),
        ("AudioStartOffset", "audio"),
        ("ClientCannotSwitchAudio", "audio"),
        ("ContainerNotSupported", "container"),
        ("MuxNotSupported", "container"),
        ("ClientRequiresHls", "container"),
        ("ClientNeedsHlsSubtitles", "container"),
        ("ClientRejectedCopy", "other"),
        ("ItemFormatsDiffer", "other"),
        ("ItemPartTrimmed", "other"),
        ("PitchShifted", "other"),
        ("SomethingNew", "other"),
    ];
    for (reason, group) in all {
        assert_eq!(group_of(reason), group, "{reason}");
    }
}

#[test]
fn a_day_starts_at_local_midnight_across_a_dst_change() {
    let paris: Tz = "Europe/Paris".parse().unwrap();
    let s = starts(utc("2026-03-30T10:00:00Z"), paris, false, 3);
    assert_eq!(
        s,
        [
            utc("2026-03-27T23:00:00Z"),
            utc("2026-03-28T23:00:00Z"),
            utc("2026-03-29T22:00:00Z"),
        ]
    );
    let ny: Tz = "America/New_York".parse().unwrap();
    let s = starts(utc("2026-11-02T15:00:00Z"), ny, false, 3);
    assert_eq!(
        s,
        [
            utc("2026-10-31T04:00:00Z"),
            utc("2026-11-01T04:00:00Z"),
            utc("2026-11-02T05:00:00Z"),
        ]
    );
}

#[test]
fn hours_are_whole_in_the_zone_and_end_with_the_current_one() {
    let kolkata: Tz = "Asia/Kolkata".parse().unwrap();
    let s = starts(utc("2026-06-01T10:20:00Z"), kolkata, true, 24);
    assert_eq!((s.len(), s[23]), (24, utc("2026-06-01T09:30:00Z")));
    assert_eq!(s[1] - s[0], Duration::hours(1));
}

fn flags(fs: &[&str]) -> Value {
    fs.iter()
        .map(|f| json!({"flag": f, "message": "m"}))
        .collect()
}

fn row(sid: &str, pid: &str, method: &str, reasons: Value, at: &str, file: i32) -> HistoryRow {
    let at = utc(at);
    HistoryRow {
        sessionId: sid.into(),
        playbackId: Some(pid.into()),
        userId: Some(1),
        mediaFileId: Some(file),
        mediaTitle: Some("T".into()),
        startedAt: at,
        lastSeenAt: at,
        playMethod: Some(method.into()),
        transcodeReasons: reasons,
        watchedMs: 1000,
    }
}

#[test]
fn only_format_reasons_make_a_playback_avoidable() {
    let starts = [utc("2026-06-01T00:00:00Z"), utc("2026-06-02T00:00:00Z")];
    let at = "2026-06-01T12:00:00Z";
    let rows = vec![
        row(
            "a",
            "p1",
            "transcode",
            flags(&["AudioCodecNotSupported"]),
            at,
            1,
        ),
        row(
            "b",
            "p2",
            "transcode",
            flags(&["AudioCodecNotSupported", "StreamLimit"]),
            at,
            2,
        ),
        row("c", "p3", "transcode", json!([]), at, 3),
        row(
            "d",
            "p4",
            "transcode",
            flags(&["SubtitleBurnIn", "VideoCodecNotSupported"]),
            at,
            4,
        ),
        row("e", "p5", "directplay", json!([]), at, 5),
    ];
    let r = report(rows, &starts);
    assert_eq!(r.transcoded, 4);
    let mut avoidable = r.avoidable.clone();
    avoidable.sort();
    assert_eq!(avoidable, [BTreeSet::from([1]), BTreeSet::from([4])]);
    let count = |g: &str| {
        r.reasons
            .iter()
            .find(|x| x["group"] == g)
            .map(|x| x["count"].clone())
    };
    assert_eq!(
        (
            count("audio"),
            count("quality_limit"),
            count("other"),
            count("subtitles")
        ),
        (
            Some(json!(2)),
            Some(json!(1)),
            Some(json!(1)),
            Some(json!(1))
        )
    );
}

#[test]
fn sessions_of_a_playback_count_once_with_the_most_demanding_decision() {
    let starts = [utc("2026-06-01T00:00:00Z")];
    let rows = vec![
        row("a", "p", "directplay", json!([]), "2026-06-01T10:00:00Z", 1),
        row(
            "b",
            "p",
            "transcode",
            flags(&["VideoCodecNotSupported"]),
            "2026-06-01T10:05:00Z",
            1,
        ),
        row("c", "p", "remux", json!([]), "2026-06-01T10:10:00Z", 1),
    ];
    let r = report(rows, &starts);
    assert_eq!(
        (
            &r.buckets[0]["directPlay"],
            &r.buckets[0]["remux"],
            &r.buckets[0]["transcode"],
            &r.buckets[0]["watchedMs"]
        ),
        (&json!(0), &json!(0), &json!(1), &json!(3000))
    );
}

#[test]
fn a_playback_that_started_before_the_range_is_left_out() {
    let starts = [utc("2026-06-02T00:00:00Z")];
    let r = report(
        vec![row("a", "p", "remux", json!([]), "2026-06-01T23:59:00Z", 1)],
        &starts,
    );
    assert_eq!(r.buckets[0]["remux"], 0);
}

#[test]
fn only_playbacks_whose_files_are_all_accepted_are_fixable() {
    let avoidable = [
        BTreeSet::from([1]),
        BTreeSet::from([2, 3]),
        BTreeSet::from([2, 4]),
        BTreeSet::new(),
    ];
    assert_eq!(fixable(&avoidable, &BTreeSet::from([1, 2, 3])), 2);
    assert_eq!(fixable(&avoidable, &BTreeSet::new()), 0);
}

#[test]
fn share_pct_rounds_to_one_decimal_and_is_zero_without_transcodes() {
    assert_eq!(share_pct(0, 0), 0.0);
    assert_eq!(share_pct(1, 3), 33.3);
    assert_eq!(share_pct(2, 3), 66.7);
    assert_eq!(share_pct(3, 3), 100.0);
}
