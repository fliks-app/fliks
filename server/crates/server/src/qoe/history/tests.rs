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

fn row(sid: &str, pid: &str, method: &str, reasons: Value, at: &str, file: i32) -> QoeRow {
    let at = utc(at);
    QoeRow {
        sessionId: sid.into(),
        playbackId: Some(pid.into()),
        userId: Some(1),
        mediaFileId: Some(file),
        mediaTitle: Some("T".into()),
        startedAt: at,
        lastSeenAt: at,
        endedAt: None,
        deviceLabel: None,
        systemName: None,
        appVersion: None,
        engine: None,
        cmcd: false,
        cmcdClaimed: false,
        playMethod: Some(method.into()),
        quality: None,
        transcodeReasons: reasons,
        videoCodec: None,
        width: None,
        height: None,
        decoderName: None,
        hwDecoder: None,
        watchedMs: 1000,
        stallCount: 0,
        stallMs: 0,
        droppedFrames: None,
        decodedFrames: None,
        avgBandwidthBps: None,
        minBandwidthBps: None,
        avgVariantBitrate: None,
        recoveryReloads: 0,
        errorCount: 0,
        medianTranscodeSpeed: None,
        stallBufferAheadS: None,
        stallBandwidthBps: None,
        cmcdThroughputBps: None,
        unrecoveredError: false,
        sampleCount: 0,
        stallCauseMs: None,
        stallReasonMs: None,
        startupMs: None,
        startupCause: None,
        fallbackReloads: 0,
        pipeline: None,
        verdict: "ok".into(),
        confidence: "low".into(),
        reasons: json!([]),
        playbackVerdict: "ok".into(),
        playbackConfidence: "low".into(),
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
            json!(["AudioCodecNotSupported"]),
            at,
            1,
        ),
        row(
            "b",
            "p2",
            "transcode",
            json!(["AudioCodecNotSupported", "StreamLimit"]),
            at,
            2,
        ),
        row("c", "p3", "transcode", json!([]), at, 3),
        row(
            "d",
            "p4",
            "transcode",
            json!(["SubtitleBurnIn", "VideoCodecNotSupported"]),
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
            json!(["VideoCodecNotSupported"]),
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
