//! The karaoke steps `Separate`, `Align`, `Melody` (`docs/spec/karaoke.md` rules 13, 18, 19): what
//! is left to do on a track, and the run of a step leased by the server's worker.
use super::jobs::{self, Meta, Step};
use super::stale::{Aligned, Pitched, Stages, Stamp, Wants};
use super::{aligner, store, worker};
use crate::sync::MutexExt;
use crate::{
    engine::EngineError, ingest::post_import::file_path, lyrics::store as lstore,
    queue::store as queue_store, state::AppState,
};
use fliks_domain::lyrics::{self as dl, Parsed, Sync, karaoke as kd};
use fliks_engine_core::api::{
    AlignLine, JobErrorClass, JobKind, JobPriority, JobRequest, JobResult, MediaInfo, MediaRef,
    MelodySpan, ModelInfo, ModelKind, ModelState, ModelsResponse, job_errors,
};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    sync::{Arc, Mutex},
};

/// A line found at this share of its words gives its start to the source row.
const SNAP_MATCHED: f64 = 0.8;
const MAX_MELODY_SPANS: usize = 100_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Opts {
    pub align: bool,
    pub melody: bool,
    /// Redo done work (rule 13): `Align` reads the source again, `Melody` alone recomputes the pitch.
    pub force: bool,
    /// Separate again stems that are present but outdated (rule 12a); false runs the lyrics steps on them.
    pub separate: bool,
}

impl Opts {
    /// What a request, the pass or a worker commit runs: every step that has work.
    pub const ALL: Self = Self {
        align: true,
        melody: true,
        force: false,
        separate: true,
    };

    /// A forced `Melody` alone recomputes the pitch; beside `Align` it only follows a new row.
    fn repitch(self) -> bool {
        self.force && !self.align
    }
}

/// Why a step failed; `code` and its params are the wire form, the `Display` text is for logs.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(tag = "code", rename_all = "snake_case")]
pub enum Failure {
    /// Percentages of the lyrics found in the vocals and the least that is kept.
    LyricsNotFoundInVocals {
        matched: u32,
        min: u32,
    },
    LyricsTooLong,
    NoWordTimed,
    /// The step's model is not installed.
    ModelMissing {
        message: String,
    },
    /// This engine cannot run the step (no ONNX runtime, no speech recogniser).
    Unsupported {
        message: String,
    },
    /// No engine runs, or it did not answer.
    EngineUnavailable {
        message: String,
    },
    Cancelled,
    /// Anything else (an unreadable file); `message` is the engine's or the server's text.
    Failed {
        message: String,
    },
}

impl Failure {
    fn low_match(matched: f64) -> Self {
        Self::LyricsNotFoundInVocals {
            matched: (matched * 100.0).round() as u32,
            min: (MIN_MATCHED * 100.0).round() as u32,
        }
    }

    /// How the queue routes it (`queue::store::next_after`): what the same input meets again fails at
    /// once, an absent engine and anything else are retried.
    pub fn class(&self) -> JobErrorClass {
        match self {
            Self::LyricsNotFoundInVocals { .. }
            | Self::LyricsTooLong
            | Self::NoWordTimed
            | Self::ModelMissing { .. }
            | Self::Unsupported { .. } => JobErrorClass::Unsupported,
            Self::EngineUnavailable { .. } => JobErrorClass::Network,
            Self::Cancelled | Self::Failed { .. } => JobErrorClass::Engine,
        }
    }

    /// The engine's typed `<code>: <text>` errors, else `Failed`.
    fn of_engine(message: String) -> Self {
        let code = message.split(':').next().unwrap_or_default();
        match code {
            job_errors::MODEL_MISSING => Self::ModelMissing { message },
            job_errors::UNSUPPORTED => Self::Unsupported { message },
            _ => Self::Failed { message },
        }
    }
}

impl From<EngineError> for Failure {
    fn from(e: EngineError) -> Self {
        match e {
            EngineError::Job { state, .. } if state == "cancelled" => Self::Cancelled,
            EngineError::Job { what, .. } => Self::of_engine(what),
            EngineError::Http {
                status, ref code, ..
            } if status < 500 => match code.as_deref() {
                Some(c @ (job_errors::MODEL_MISSING | job_errors::UNSUPPORTED)) => {
                    Self::of_engine(format!("{c}: {e}"))
                }
                _ => Self::Failed {
                    message: e.to_string(),
                },
            },
            e => Self::EngineUnavailable {
                message: e.to_string(),
            },
        }
    }
}

impl From<String> for Failure {
    fn from(message: String) -> Self {
        Self::Failed { message }
    }
}

impl From<&str> for Failure {
    fn from(e: &str) -> Self {
        e.to_owned().into()
    }
}

impl From<sqlx::Error> for Failure {
    fn from(e: sqlx::Error) -> Self {
        e.to_string().into()
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::LyricsNotFoundInVocals { matched, .. } => {
                write!(f, "only {matched} % of the lyrics were found in the vocals")
            }
            Self::LyricsTooLong => f.write_str("the lyrics are too long to align"),
            Self::NoWordTimed => f.write_str("no lyrics word could be timed"),
            Self::Cancelled => f.write_str("cancelled"),
            Self::ModelMissing { message }
            | Self::Unsupported { message }
            | Self::EngineUnavailable { message }
            | Self::Failed { message } => f.write_str(message),
        }
    }
}

/// Align results matching fewer lyric words than this are not saved (rule 18).
pub(super) const MIN_MATCHED: f64 = 0.17;

pub struct Track {
    pub file: i32,
    pub path: PathBuf,
    pub info: Option<MediaInfo>,
    pub duration_ms: Option<i32>,
}

/// The track's file ([`store::track_file`]) with its path, probe and duration.
pub async fn track(st: &AppState, item: i32) -> Result<Track, String> {
    let file = store::track_file(&st.db, item)
        .await
        .map_err(|e| e.to_string())?
        .ok_or("the track has no file")?;
    let (path, info) = file_path(st, file)
        .await
        .map_err(|e| e.to_string())?
        .ok_or("the file has no contained path")?;
    let stamped: Option<i32> =
        sqlx::query_scalar(r#"SELECT "durationMs" FROM track_details WHERE "itemId" = $1"#)
            .bind(item)
            .fetch_optional(&st.db)
            .await
            .map_err(|e| e.to_string())?
            .flatten();
    let duration_ms = stamped.or_else(|| {
        info.as_ref()
            .and_then(|i| i.duration_seconds)
            .map(|s| (s * 1000.0) as i32)
    });
    Ok(Track {
        file,
        path,
        info,
        duration_ms,
    })
}

/// The model a job of `kind` names (rule 2): the engine's default when installed, else the first installed one.
pub fn installed_model(models: &[ModelInfo], kind: ModelKind) -> Option<&ModelInfo> {
    let mut installed = models
        .iter()
        .filter(|m| m.kind == kind && m.state == ModelState::Installed);
    installed.clone().find(|m| m.default).or(installed.next())
}

/// `file` has a stem of every kind, current or not; false when unknown.
pub(super) async fn stems_present(st: &AppState, file: i32) -> bool {
    store::rows(&st.db, file).await.is_ok_and(|rows| {
        store::KINDS
            .iter()
            .all(|k| rows.iter().any(|r| r.kind == *k))
    })
}

/// The kinds `Separate` makes for `opts`: without `separate`, only the ones with no stem at all.
async fn to_separate(
    st: &AppState,
    file: i32,
    wants: &Wants,
    opts: Opts,
) -> sqlx::Result<Vec<&'static str>> {
    let missing = store::missing(&st.db, file, wants.separate.as_ref()).await?;
    if opts.separate || missing.is_empty() {
        return Ok(missing);
    }
    let held = store::rows(&st.db, file).await?;
    Ok(missing
        .into_iter()
        .filter(|k| !held.iter().any(|r| r.kind == *k))
        .collect())
}

/// The first step of `opts` after `after` with work on `item`'s `file`: `Separate` lacks a kind, or
/// a lyrics step has work, its feature and model (they need the vocals stem).
pub(super) async fn next_step(
    st: &AppState,
    item: i32,
    file: i32,
    opts: Opts,
    after: Option<Step>,
) -> Result<Option<Step>, String> {
    let models = super::engine_models(st).await.map_err(|e| e.to_string())?;
    let wants = Wants::of(&models);
    if after.is_none()
        && !to_separate(st, file, &wants, opts)
            .await
            .map_err(|e| e.to_string())?
            .is_empty()
    {
        return Ok(Some(Step::Separate));
    }
    let stems = store::rows(&st.db, file).await.map_err(|e| e.to_string())?;
    let Some(vocals) = stems.iter().find(|r| r.kind == "vocals") else {
        return Ok(None);
    };
    let audio = vocals.audio.as_deref();
    let caps = super::caps(st).await;
    let mut rows = lstore::list(&st.db, item)
        .await
        .map_err(|e| e.to_string())?;
    lstore::sort(&mut rows);
    let later = |s: Step| after.is_none_or(|a| a < s);
    if later(Step::Align) && opts.align && caps.align {
        let rejected = super::jobs::rejected(&st.db, file)
            .await
            .map_err(|e| e.to_string())?;
        let choice = aligner::choice(st).await;
        if align_plan(&models, &choice, &rows, audio).is_some_and(|p| {
            p.due(&rows, opts.force) && (opts.force || !p.refused(rejected.as_ref()))
        }) {
            return Ok(Some(Step::Align));
        }
    }
    if later(Step::Melody)
        && opts.melody
        && caps.melody
        && let Some(r) = melody_of(&rows)
    {
        let redo = opts.repitch() || pitch_outdated(r, wants.melody.as_ref(), audio);
        if melody_spans(r, redo).is_some()
            && (!redo || !lstore::is_ultrastar(&st.db, r.id).await.unwrap_or(true))
        {
            return Ok(Some(Step::Melody));
        }
    }
    Ok(None)
}

/// The steps of `item` holding an outdated result (rule 12a), as the next run would see them.
pub async fn outdated(st: &AppState, item: i32, models: &ModelsResponse) -> sqlx::Result<Stages> {
    let wants = Wants::of(models);
    let file = store::track_file(&st.db, item).await?;
    let stems = match file {
        Some(f) => store::rows(&st.db, f).await?,
        None => vec![],
    };
    let separate = wants
        .separate
        .as_ref()
        .is_some_and(|w| stems.iter().any(|r| !r.current(Some(w))));
    let mut rows = lstore::list(&st.db, item).await?;
    lstore::sort(&mut rows);
    let choice = aligner::choice(st).await;
    let rejected = match file {
        Some(f) => super::jobs::rejected(&st.db, f).await?,
        None => None,
    };
    let (align, melody) =
        lyrics_outdated(&rows, models, &choice, &wants, store::vocals_audio(&stems));
    Ok(Stages {
        separate,
        align: align.is_some_and(|p| !p.refused(rejected.as_ref())),
        melody,
    })
}

/// The plan of an outdated generated row, and whether the pitch is outdated, from rule 66's order;
/// `vocals` the `audioSha256` of the vocals stem held.
pub(super) fn lyrics_outdated<'a>(
    rows: &'a [lstore::Row],
    models: &ModelsResponse,
    choice: &aligner::Choice,
    wants: &Wants,
    vocals: Option<&str>,
) -> (Option<AlignPlan<'a>>, bool) {
    let align = align_plan(models, choice, rows, vocals).filter(|p| p.outdated(rows));
    let melody = melody_of(rows).is_some_and(|r| pitch_outdated(r, wants.melody.as_ref(), vocals));
    (align, melody)
}

/// The row's pitch came from a `Melody` that `want` would not make today, or from other vocals.
fn pitch_outdated(r: &lstore::Row, want: Option<&Stamp>, vocals: Option<&str>) -> bool {
    r.pitched_by
        .as_ref()
        .zip(want)
        .is_some_and(|(p, w)| p.stale(w, vocals))
}

/// The engine job a step runs now, with its request, and whether the heartbeat stopped the step.
pub(super) type EngineJob = Arc<Mutex<(bool, Option<(String, JobRequest)>)>>;

/// A step the server's worker leased.
pub(super) struct Lease {
    pub id: i64,
    pub attempt: i32,
    pub file: i32,
    pub meta: Meta,
    pub priority: JobPriority,
    /// Set once the heartbeat saw a cancel or a lost lease, with the engine job running now.
    pub engine: EngineJob,
    pub progress: crate::engine::Progress,
}

impl Lease {
    fn fence(&self) -> (i64, &'static str, i32) {
        (self.id, worker::KEY, self.attempt)
    }
}

/// How a step ended: `committed` false when its lease was lost or deleted before the commit, or when
/// the track moved to another file (its own chain goes on).
pub(super) struct Ran {
    pub committed: bool,
    /// The provider that ran a `Separate`.
    pub provider: Option<String>,
}

pub(super) struct StepError {
    pub failure: Failure,
    /// The `Align` whose result was rejected (rule 18).
    pub rejected: Option<Box<Aligned>>,
}

macro_rules! step_error_from {
    ($($t:ty),*) => {$(
        impl From<$t> for StepError {
            fn from(e: $t) -> Self {
                Self { failure: e.into(), rejected: None }
            }
        }
    )*};
}
step_error_from!(Failure, EngineError, sqlx::Error, String, &str);

/// Runs a leased step and commits what it made under the lease's fence.
pub(super) async fn execute(st: &AppState, lease: &Lease, step: Step) -> Result<Ran, StepError> {
    let t = track(st, lease.meta.item)
        .await
        .map_err(|message| Failure::Unsupported { message })?;
    if t.file != lease.file {
        finish_empty(st, lease, false).await?;
        return Ok(Ran {
            committed: false,
            provider: None,
        });
    }
    let models = super::engine_models(st).await?;
    match step {
        Step::Separate => separate(st, lease, &t, &models).await,
        Step::Align => align(st, lease, &t, &models).await,
        Step::Melody => melody(st, lease, &t, &models).await,
    }
}

async fn announce(st: &AppState, ended: Option<crate::tasks::Ended>) {
    if let Some(e) = ended {
        crate::tasks::exec::worker::announce(st, e).await;
    }
}

/// Ends the lease `done` with nothing written: the step had no work left; `chain` when its chain goes on.
async fn finish_empty(st: &AppState, lease: &Lease, chain: bool) -> Result<Ran, StepError> {
    let (id, key, attempt) = lease.fence();
    let mut tx = st.db.begin().await?;
    let committed = queue_store::lock_leased(&mut tx, id, key, attempt).await?;
    if committed {
        let result = chain.then(|| jobs::chained(serde_json::json!({})));
        let ended = queue_store::done_in(&mut tx, id, result).await?;
        tx.commit().await?;
        announce(st, ended).await;
    }
    Ok(Ran {
        committed,
        provider: None,
    })
}

/// Submits `req`, keeping its id on the lease for the heartbeat to cancel.
async fn run_job(st: &AppState, lease: &Lease, req: &JobRequest) -> Result<JobResult, Failure> {
    let id = st.engine.submit_job(req).await?;
    let stopped = {
        let mut g = lease.engine.lock_clean();
        g.1 = Some((id.clone(), req.clone()));
        g.0
    };
    if stopped {
        let _ = st.engine.cancel_job(&id).await;
    }
    let done = st
        .engine
        .wait_job(id, req, Some(lease.progress.clone()))
        .await;
    lease.engine.lock_clean().1 = None;
    Ok(done?)
}

/// Rule 14, then the sweep of rule 15.
pub async fn evict(st: &AppState) {
    let budget = super::budget_bytes(st).await;
    if let Err(e) = store::evict(&st.db, budget).await {
        tracing::warn!("karaoke eviction failed: {e}");
    }
    if let Err(e) = store::sweep(st).await {
        tracing::warn!("karaoke sweep failed: {e}");
    }
}

/// Makes the missing stems, written straight into the stems folder, with the source's audio identity.
async fn separate(
    st: &AppState,
    lease: &Lease,
    t: &Track,
    models: &ModelsResponse,
) -> Result<Ran, StepError> {
    let wants = Wants::of(models);
    let missing = to_separate(st, t.file, &wants, lease.meta.opts).await?;
    if missing.is_empty() {
        return finish_empty(st, lease, true).await;
    }
    let sep = wants
        .separate
        .as_ref()
        .ok_or_else(|| Failure::ModelMissing {
            message: "no separation model is installed".into(),
        })?;
    let info = t.info.clone().ok_or("the file was not probed")?;
    let audio = store::audio_sha256(st, t.file, &t.path, JobPriority::High).await?;
    let dir = store::file_dir(t.file);
    tokio::fs::create_dir_all(&dir)
        .await
        .map_err(|e| e.to_string())?;
    let tag = crate::config::random_hex(4);
    let at = |k: &str| {
        missing.contains(&k).then(|| {
            dir.join(format!("{k}-{tag}.opus"))
                .to_string_lossy()
                .into_owned()
        })
    };
    let req = JobRequest {
        kind: JobKind::Separate {
            info,
            model: Some(sep.model.clone()),
            vocals: at("vocals"),
            instrumental: at("instrumental"),
            guide: None,
            guide_vocals_gain: None,
            bitrate_kbps: None,
            providers: Some(super::verified_providers(st).await),
            model_version: None,
        },
        media: MediaRef {
            media_file_id: t.file as u32,
            path: t.path.to_string_lossy().into_owned(),
        },
        priority: Some(lease.priority),
        force: false,
    };
    let JobResult::Separate { separate: s } = run_job(st, lease, &req).await? else {
        return Err("the engine answered another result".into());
    };
    let duration_ms = (s.duration_seconds * 1000.0).round() as i32;
    let mut rows = vec![];
    for (kind, stem) in [("vocals", &s.vocals), ("instrumental", &s.instrumental)] {
        if !missing.contains(&kind) {
            continue;
        }
        let stem = stem.as_ref().ok_or("the engine wrote no stem")?;
        rows.push(store::New {
            file: t.file,
            kind,
            model: &s.model,
            model_version: &s.model_version,
            provider: &s.provider,
            path: &stem.path,
            size: stem.bytes as i64,
            duration_ms,
            revision: s.revision,
            audio: Some(&audio),
        });
    }
    let committed = store::commit_stems(st, lease.fence(), &rows).await?;
    if committed {
        evict(st).await;
    } else {
        for r in &rows {
            let _ = tokio::fs::remove_file(r.path).await;
        }
    }
    Ok(Ran {
        committed,
        provider: Some(s.provider),
    })
}

fn ms(v: i64) -> u32 {
    v.clamp(0, i64::from(u32::MAX)) as u32
}

/// The text `Align` times: the best main row of rule 66's order but the unreviewed generated one,
/// unless a word-synced or reviewed one exists.
fn align_source(rows: &[lstore::Row]) -> Option<&lstore::Row> {
    let mains: Vec<_> = rows
        .iter()
        .filter(|r| r.kind == "main" && !replaceable(r))
        .collect();
    let done = mains
        .iter()
        .any(|r| r.sync == "word" || (r.source == "generated" && r.reviewed));
    mains
        .first()
        .copied()
        .filter(|r| !done && !kd::align_request(&r.doc.0).is_empty())
}

/// `doc` on the audio's clock: the row's `offsetMs` (positive shows the text sooner) folded into its times.
fn on_audio(doc: &dl::Doc, offset_ms: i32) -> dl::Doc {
    match offset_ms {
        0 => doc.clone(),
        o => kd::retimed(doc, -f64::from(o), 1.0),
    }
}

/// A short digest of the lines `Align` times, kept with its result and its rejection.
fn text_digest(request: &[kd::Request]) -> String {
    let mut h = Sha256::new();
    for r in request {
        h.update(r.text.as_bytes());
        h.update(b"\n");
    }
    h.finalize()[..8]
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// An unreviewed generated row, which a new `Align` replaces.
fn replaceable(r: &lstore::Row) -> bool {
    r.kind == "main" && r.source == "generated" && !r.reviewed
}

/// What an `Align` of the track would send.
pub(super) struct AlignPlan<'a> {
    src: &'a lstore::Row,
    /// The source on the audio's clock.
    doc: dl::Doc,
    request: Vec<kd::Request>,
    pub(super) language: Option<String>,
    /// The aligner as it would stamp its result.
    pub(super) want: Stamp,
    /// The quality model, which reads the source audio.
    quality: bool,
    text: String,
    /// `audioSha256` of the vocals stem it reads.
    audio: Option<String>,
}

impl AlignPlan<'_> {
    /// The generated row exists and another aligner, version, revision or text made it.
    pub(super) fn outdated(&self, rows: &[lstore::Row]) -> bool {
        rows.iter().find(|r| replaceable(r)).is_some_and(|g| {
            g.aligned_by
                .as_ref()
                .is_none_or(|a| a.stale(&self.want, &self.text, self.audio.as_deref()))
        })
    }

    fn due(&self, rows: &[lstore::Row], force: bool) -> bool {
        force || !rows.iter().any(replaceable) || self.outdated(rows)
    }

    /// The same aligner already rejected the same text (rule 18).
    pub(super) fn refused(&self, rejected: Option<&Aligned>) -> bool {
        rejected.is_some_and(|r| !r.stale(&self.want, &self.text, self.audio.as_deref()))
    }

    /// The stamp of this plan's result.
    pub(super) fn stamp(&self, matched: f64, fallback: Option<String>) -> Aligned {
        Aligned {
            by: self.want.clone(),
            text: self.text.clone(),
            matched,
            fallback,
            audio: self.audio.clone(),
        }
    }
}

pub(super) fn align_plan<'a>(
    models: &ModelsResponse,
    choice: &aligner::Choice,
    rows: &'a [lstore::Row],
    vocals: Option<&str>,
) -> Option<AlignPlan<'a>> {
    let src = align_source(rows)?;
    let doc = on_audio(&src.doc.0, src.offset_ms);
    let request = kd::align_request(&doc);
    let language = aligner::language_of(&src.lang, &src.doc.0);
    let m = aligner::aligner(
        &models.models,
        language.as_deref(),
        &choice.overrides,
        choice.quality,
    )?;
    let (quality, want) = (
        m.id == aligner::QUALITY_MODEL,
        Stamp::current(m, models.revisions.align),
    );
    Some(AlignPlan {
        src,
        text: text_digest(&request),
        doc,
        request,
        language,
        quality,
        want,
        audio: vocals.map(str::to_owned),
    })
}

/// The quality model times the full mix, reading word ends from the vocals; the others the vocals.
fn align_media<'a>(
    quality: bool,
    source: &'a Path,
    vocals: &'a Path,
) -> (&'a Path, Option<&'a Path>) {
    if quality {
        (source, Some(vocals))
    } else {
        (vocals, None)
    }
}

/// The vocals stem among a file's `stems`, which the lyrics steps read.
fn vocals_path(stems: &[store::Row]) -> Result<PathBuf, Failure> {
    stems
        .iter()
        .find(|r| r.kind == "vocals")
        .map(|r| PathBuf::from(&r.path))
        .ok_or_else(|| "the vocals stem is missing".into())
}

async fn align(
    st: &AppState,
    lease: &Lease,
    t: &Track,
    models: &ModelsResponse,
) -> Result<Ran, StepError> {
    let item = lease.meta.item;
    let force = lease.meta.opts.force;
    let mut rows = lstore::list(&st.db, item).await?;
    lstore::sort(&mut rows);
    let choice = aligner::choice(st).await;
    let rejected = super::jobs::rejected(&st.db, t.file).await?;
    let stems = store::rows(&st.db, t.file).await?;
    let Some(plan) = align_plan(models, &choice, &rows, store::vocals_audio(&stems))
        .filter(|p| p.due(&rows, force) && (force || !p.refused(rejected.as_ref())))
    else {
        return finish_empty(st, lease, true).await;
    };
    let vocals = vocals_path(&stems)?;
    let (media, voicing) = align_media(plan.quality, &t.path, &vocals);
    let kind = JobKind::Align {
        lines: plan
            .request
            .iter()
            .map(|r| AlignLine {
                text: r.text.clone(),
                start_ms: r.start.map(ms),
                end_ms: r
                    .end
                    .zip(r.start)
                    .filter(|(e, s)| e >= s)
                    .map(|(e, _)| ms(e)),
            })
            .collect(),
        language: plan.language.clone(),
        model: Some(plan.want.model.clone()),
        providers: Some(super::verified_providers(st).await),
        voicing: voicing.map(|v| v.to_string_lossy().into_owned()),
    };
    if let Err(e) = fliks_engine_core::jobs::align::validate(&kind) {
        return Err(if e.contains("at most") {
            Failure::LyricsTooLong
        } else {
            Failure::Unsupported { message: e }
        }
        .into());
    }
    let req = JobRequest {
        kind,
        media: MediaRef {
            media_file_id: t.file as u32,
            path: media.to_string_lossy().into_owned(),
        },
        priority: Some(lease.priority),
        force: false,
    };
    let JobResult::Align { align: a } = run_job(st, lease, &req).await? else {
        return Err("the engine answered another result".into());
    };
    let placed: Vec<kd::Placed> = a
        .lines
        .iter()
        .map(|l| kd::Placed {
            line: l.line as usize,
            start: i64::from(l.start_ms),
            end: i64::from(l.end_ms),
            words: l
                .words
                .iter()
                .map(|w| kd::Word {
                    byte_start: w.byte_start as usize,
                    byte_end: w.byte_end as usize,
                    start: i64::from(w.start_ms),
                    end: i64::from(w.end_ms),
                    guessed: w.guessed,
                })
                .collect(),
        })
        .collect();
    let doc = kd::from_alignment(&plan.doc, &plan.request, &placed);
    if doc.lines.is_empty() {
        return Err(Failure::NoWordTimed.into());
    }
    if a.matched < MIN_MATCHED {
        return Err(StepError {
            failure: Failure::low_match(a.matched),
            rejected: Some(Box::new(plan.stamp(a.matched, a.fallback.clone()))),
        });
    }
    let src = plan.src;
    let (id, key, attempt) = lease.fence();
    let mut tx = st.db.begin().await?;
    if !queue_store::lock_leased(&mut tx, id, key, attempt).await? {
        return Ok(Ran {
            committed: false,
            provider: None,
        });
    }
    if !lstore::lock_for_align(&mut tx, src.id, &src.doc.0, (item, &src.lang)).await? {
        tracing::info!("karaoke align of item #{item} dropped: the lyrics changed meanwhile");
        let ended =
            queue_store::done_in(&mut tx, id, Some(jobs::chained(serde_json::json!({})))).await?;
        tx.commit().await?;
        announce(st, ended).await;
        return Ok(Ran {
            committed: true,
            provider: None,
        });
    }
    // A line-synced source follows the audio: lines the engine found take its time, the others the fit.
    if src.sync == "line" && !src.reviewed {
        let fitted = match a.lrc_fit {
            Some(f) => kd::retimed(&plan.doc, f.offset_ms, f.scale),
            None => plan.doc.clone(),
        };
        let found: Vec<_> = a
            .lines
            .iter()
            .filter(|l| l.repeat == 0 && l.matched >= SNAP_MATCHED)
            .map(|l| (l.line as usize, i64::from(l.start_ms)))
            .collect();
        let snapped = kd::snapped(&fitted, &plan.request, &found);
        if snapped != src.doc.0 {
            lstore::retime(&mut tx, src.id, &src.doc.0, &snapped).await?;
        }
    }
    let stamp = plan.stamp(a.matched, a.fallback.clone());
    let row = lstore::upsert_in(
        &mut tx,
        &lstore::New {
            item,
            file: Some(t.file),
            kind: "main",
            lang: &src.lang,
            source: "generated",
            source_ref: None,
            parsed: &Parsed {
                sync: Sync::Word,
                doc,
                ..Parsed::default()
            },
            raw: None,
            duration_ms: t.duration_ms,
            reviewed: false,
        },
    )
    .await?;
    lstore::stamp_alignment(&mut tx, row, &stamp).await?;
    let result = jobs::chained(serde_json::json!({ "matched": a.matched }));
    let ended = queue_store::done_in(&mut tx, id, Some(result)).await?;
    tx.commit().await?;
    announce(st, ended).await;
    Ok(Ran {
        committed: true,
        provider: None,
    })
}

/// The first word-synced main row of rule 66's order.
pub async fn melody_target(st: &AppState, item: i32) -> sqlx::Result<Option<lstore::Row>> {
    let mut rows = lstore::list(&st.db, item).await?;
    lstore::sort(&mut rows);
    Ok(melody_of(&rows).cloned())
}

fn melody_of(rows: &[lstore::Row]) -> Option<&lstore::Row> {
    rows.iter().find(|r| r.kind == "main" && r.sync == "word")
}

/// The spans a `Melody` would look at: the row has cues and, unless `repitch`, no pitch yet.
fn melody_spans(r: &lstore::Row, repitch: bool) -> Option<Vec<(i64, i64)>> {
    let spans = kd::line_spans(&r.doc.0);
    (!spans.is_empty() && (repitch || !has_pitch(&r.doc.0))).then_some(spans)
}

pub fn has_pitch(d: &dl::Doc) -> bool {
    d.lines
        .iter()
        .flat_map(|l| &l.cues)
        .any(|c| c.pitch.is_some())
}

/// Writes the pitch of `notes` and its stamp into row `id` only if its `doc` is still `snapshot`; false when it moved.
pub async fn write_pitch(
    db: &mut sqlx::PgConnection,
    id: i32,
    snapshot: &dl::Doc,
    notes: &[Vec<kd::Note>],
    by: &Pitched,
) -> sqlx::Result<bool> {
    let mut tx = sqlx::Connection::begin(db).await?;
    let current: Option<sqlx::types::Json<dl::Doc>> =
        sqlx::query_scalar("SELECT doc FROM lyrics WHERE id = $1 FOR UPDATE")
            .bind(id)
            .fetch_optional(&mut *tx)
            .await?;
    let Some(mut doc) = current.map(|d| d.0).filter(|d| d == snapshot) else {
        return Ok(false);
    };
    kd::apply_pitch(&mut doc, notes);
    sqlx::query(r#"UPDATE lyrics SET doc = $2, "pitchedBy" = $3 WHERE id = $1"#)
        .bind(id)
        .bind(sqlx::types::Json(&doc))
        .bind(sqlx::types::Json(by))
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(true)
}

async fn melody(
    st: &AppState,
    lease: &Lease,
    t: &Track,
    models: &ModelsResponse,
) -> Result<Ran, StepError> {
    let item = lease.meta.item;
    let Some(want) = Wants::of(models).melody else {
        return finish_empty(st, lease, true).await;
    };
    let Some(target) = melody_target(st, item).await? else {
        return finish_empty(st, lease, true).await;
    };
    let stems = store::rows(&st.db, t.file).await?;
    let audio = store::vocals_audio(&stems);
    let redo = lease.meta.opts.repitch() || pitch_outdated(&target, Some(&want), audio);
    let Some(spans) = melody_spans(&target, redo) else {
        return finish_empty(st, lease, true).await;
    };
    // An UltraStar row's notes are authored: a forced run would replace them for good.
    if redo && lstore::is_ultrastar(&st.db, target.id).await? {
        return finish_empty(st, lease, true).await;
    }
    if spans.len() > MAX_MELODY_SPANS {
        return Err(Failure::LyricsTooLong.into());
    }
    let vocals = vocals_path(&stems)?;
    let offset = i64::from(target.offset_ms);
    let req = JobRequest {
        kind: JobKind::Melody {
            spans: spans
                .iter()
                .map(|(s, e)| MelodySpan {
                    start_ms: ms(*s - offset),
                    end_ms: ms((*e).max(*s + 1) - offset),
                })
                .collect(),
            model: Some(want.model.clone()),
        },
        media: MediaRef {
            media_file_id: t.file as u32,
            path: vocals.to_string_lossy().into_owned(),
        },
        priority: Some(lease.priority),
        force: false,
    };
    let JobResult::Melody { melody: m } = run_job(st, lease, &req).await? else {
        return Err("the engine answered another result".into());
    };
    let notes: Vec<Vec<kd::Note>> = m
        .spans
        .iter()
        .map(|s| {
            s.iter()
                .map(|n| {
                    let at = |v: u32| i64::from(v) + offset;
                    (at(n.start_ms), at(n.end_ms), n.midi)
                })
                .collect()
        })
        .collect();
    let by = Pitched {
        by: Stamp {
            model: m.model.clone(),
            version: m.model_version.clone(),
            revision: m.revision,
        },
        analysis: m.analysis,
        audio: audio.map(str::to_owned),
    };
    let (id, key, attempt) = lease.fence();
    let mut tx = st.db.begin().await?;
    if !queue_store::lock_leased(&mut tx, id, key, attempt).await? {
        return Ok(Ran {
            committed: false,
            provider: None,
        });
    }
    if !write_pitch(&mut tx, target.id, &target.doc.0, &notes, &by).await? {
        tracing::info!("karaoke melody of item #{item} dropped: the lyrics changed meanwhile");
    }
    let ended =
        queue_store::done_in(&mut tx, id, Some(jobs::chained(serde_json::json!({})))).await?;
    tx.commit().await?;
    announce(st, ended).await;
    Ok(Ran {
        committed: true,
        provider: None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[tokio::test]
    async fn a_database_error_when_queueing_is_a_refusal_not_idle() {
        let pool = sqlx::PgPool::connect_lazy("postgres://unused@localhost/unused").unwrap();
        pool.close().await;
        let st = AppState::new(
            pool,
            crate::config::Config::from_lookup(|_| None),
            "0123456789abcdef0123456789abcdef",
        );
        let start = super::super::jobs::enqueue(&st, 1, Opts::ALL, 2, Some(1), None, false).await;
        assert_eq!(
            start,
            super::super::jobs::Start::Refused(super::super::jobs::Refusal::Unavailable)
        );
    }

    fn row(id: i32, source: &str, sync: &str, reviewed: bool) -> lstore::Row {
        lstore::Row {
            id,
            item_id: 1,
            kind: "main".into(),
            lang: "fr".into(),
            sync: sync.into(),
            source: source.into(),
            source_ref: None,
            offset_ms: 0,
            doc: sqlx::types::Json(
                serde_json::from_value(
                    serde_json::json!({"agents": [], "lines": [{"text": "a b"}]}),
                )
                .unwrap(),
            ),
            reviewed,
            preferred: false,
            aligned_by: None,
            pitched_by: None,
        }
    }

    fn models() -> ModelsResponse {
        let model = |id: &str, kind: &str| {
            serde_json::json!({
                "id": id, "kind": kind, "name": id, "version": "1", "default": true,
                "state": "installed", "languages": ["fr"], "files": [], "downloadedBytes": 0,
                "homepage": "", "sizeBytes": 0, "diskBytes": 0, "outdated": false, "verifying": false,
                "licence": {"name": "l", "text": "t", "clear": true}
            })
        };
        serde_json::from_value(serde_json::json!({
            "runtime": {"onnx": true, "providers": [], "whisper": false, "rubberband": false},
            "modelsDir": "/m", "usedBytes": 0, "orphans": [],
            "models": [model("fr", "alignment"), model("pitch", "melody")],
            "revisions": {"separate": 2, "align": 2, "melody": 2}
        }))
        .unwrap()
    }

    fn choice() -> aligner::Choice {
        aligner::Choice {
            overrides: HashMap::new(),
            quality: false,
        }
    }

    #[test]
    fn the_quality_aligner_reads_the_source_audio_and_the_others_the_vocals() {
        let (src, vocals) = (Path::new("/m/a.flac"), Path::new("/s/vocals.wav"));
        assert_eq!(align_media(true, src, vocals), (src, Some(vocals)));
        assert_eq!(align_media(false, src, vocals), (vocals, None));
    }

    fn with_pitch(mut r: lstore::Row) -> lstore::Row {
        r.doc = sqlx::types::Json(
            serde_json::from_value(serde_json::json!({"agents": [], "lines": [
                {"text": "a", "start": 0, "end": 900,
                 "cues": [{"start": 0, "end": 900, "byteStart": 0, "byteEnd": 1, "pitch": 60.0}]}]}))
            .unwrap(),
        );
        r
    }

    fn opts(align: bool, melody: bool, force: bool) -> Opts {
        Opts {
            align,
            melody,
            force,
            separate: true,
        }
    }

    #[test]
    fn a_prepared_track_has_no_work_until_it_is_forced_or_outdated() {
        let (models, choice) = (models(), choice());
        let mut done = [
            with_pitch(row(1, "generated", "word", false)),
            row(2, "lrclib", "line", false),
        ];
        let plan = align_plan(&models, &choice, &done, Some("a")).unwrap();
        let stamp = plan.stamp(0.9, None);
        done[0].aligned_by = Some(sqlx::types::Json(stamp.clone()));
        let plan = align_plan(&models, &choice, &done, Some("a")).unwrap();
        assert_eq!(
            plan.src.id, 2,
            "the source is read, never the generated row"
        );
        assert!(!plan.due(&done, false));
        assert!(plan.due(&done, true));
        assert!(melody_spans(&done[0], false).is_none());
        assert!(melody_spans(&done[0], opts(false, true, true).repitch()).is_some());
        let mut older = done.clone();
        older[0].aligned_by.as_mut().unwrap().by.revision = 1;
        assert!(plan.due(&older, false), "an older revision is outdated");
        let mut changed = done.clone();
        changed[1].doc.0.lines[0].text = "a c".into();
        let edited = align_plan(&models, &choice, &changed, Some("a")).unwrap();
        assert!(edited.outdated(&changed), "the source text changed");
        assert!(edited.refused(Some(&edited.stamp(0.1, None))));
        assert!(!edited.refused(Some(&stamp)), "a rejection of another text");
        let rerecorded = align_plan(&models, &choice, &done, Some("b")).unwrap();
        assert!(rerecorded.due(&done, false), "vocals of a new recording");
    }

    #[test]
    fn the_pitch_is_outdated_only_when_a_melody_made_it() {
        let want = Wants::of(&models()).melody.unwrap();
        let mut r = with_pitch(row(1, "generated", "word", false));
        assert!(!pitch_outdated(&r, Some(&want), None), "authored pitch");
        let mut by = Pitched {
            by: want.clone(),
            analysis: None,
            audio: Some("a".into()),
        };
        r.pitched_by = Some(sqlx::types::Json(by.clone()));
        assert!(!pitch_outdated(&r, Some(&want), Some("a")));
        assert!(
            pitch_outdated(&r, Some(&want), Some("b")),
            "a new recording"
        );
        by.by.version = "0".into();
        r.pitched_by = Some(sqlx::types::Json(by));
        assert!(pitch_outdated(&r, Some(&want), None));
        assert!(!pitch_outdated(&r, None, None), "nothing can redo it");
    }

    #[test]
    fn a_forced_sync_leaves_a_reviewed_row_and_a_forced_melody_needs_a_synced_row() {
        let reviewed = [
            with_pitch(row(1, "generated", "word", true)),
            row(2, "lrclib", "line", false),
        ];
        assert!(align_source(&reviewed).is_none());
        assert!(melody_of(&[row(2, "lrclib", "line", false)]).is_none());
    }

    #[test]
    fn the_row_offset_is_folded_into_the_times_the_engine_reads() {
        let doc: dl::Doc = serde_json::from_value(serde_json::json!({"agents": [], "lines": [
            {"text": "a", "start": 1000, "end": 2000}, {"text": "b", "start": 300}]}))
        .unwrap();
        // Shown 500 ms sooner: each line is sung 500 ms before its written time.
        let shown_sooner = on_audio(&doc, 500);
        let starts: Vec<_> = shown_sooner.lines.iter().map(|l| l.start).collect();
        assert_eq!(starts, [Some(500), Some(0)]);
        assert_eq!(shown_sooner.lines[0].end, Some(1500));
        assert_eq!(on_audio(&doc, -500).lines[1].start, Some(800));
        assert_eq!(on_audio(&doc, 0), doc);
    }

    #[test]
    fn engine_errors_map_to_codes_a_client_can_name() {
        let job = |state: &str, what: &str| {
            Failure::from(EngineError::Job {
                state: state.into(),
                what: what.into(),
            })
        };
        assert!(matches!(
            job("failed", "model_missing: no such model"),
            Failure::ModelMissing { .. }
        ));
        assert!(matches!(
            job("failed", "unsupported: no ONNX runtime"),
            Failure::Unsupported { .. }
        ));
        assert_eq!(job("cancelled", "x"), Failure::Cancelled);
        assert!(matches!(job("failed", "bad audio"), Failure::Failed { .. }));
        assert!(matches!(
            Failure::from(EngineError::NotRunning),
            Failure::EngineUnavailable { .. }
        ));
        assert_eq!(job("failed", "bad audio").class(), JobErrorClass::Engine);
        assert_eq!(
            Failure::from(EngineError::NotRunning).class(),
            JobErrorClass::Network
        );
        assert_eq!(Failure::low_match(0.1).class(), JobErrorClass::Unsupported);
        let wire = serde_json::to_value(job("failed", "model_missing: m")).unwrap();
        assert_eq!(wire["code"], "model_missing");
    }

    #[test]
    fn a_forced_melody_beside_a_sync_only_follows_the_new_row() {
        let o = opts(true, true, true);
        assert!(!o.repitch());
        assert!(opts(false, true, true).repitch());
        assert!(!opts(false, true, false).repitch());
        let sung = with_pitch(row(1, "generated", "word", false));
        assert!(melody_spans(&sung, false).is_none());
        assert!(melody_spans(&sung, true).is_some());
    }

    #[test]
    fn a_realign_reads_the_source_lyrics_and_keeps_the_generated_row() {
        let rows = [
            row(1, "generated", "word", false),
            row(2, "lrclib", "line", false),
        ];
        assert_eq!(align_source(&rows).map(|r| r.id), Some(2));
        let reviewed = [
            row(1, "generated", "word", true),
            row(2, "lrclib", "line", false),
        ];
        assert!(align_source(&reviewed).is_none());
    }
}
