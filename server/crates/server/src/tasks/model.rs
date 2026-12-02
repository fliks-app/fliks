//! The task row and what creates one (`unified-activity` D2, D4, D10).
use chrono::{DateTime, Utc};
use serde_json::{Map, Value, json};
use sqlx::FromRow;

/// Integer priority bands, highest first (D10).
pub mod band {
    pub use crate::queue::priority::{BACKGROUND, NORMAL, PROGRAMME, USER, VERIFY};
    pub const URGENT: i32 = 3;
}

/// D10: `urgent` and `user` run High, `programme` and `normal` Normal, the rest Low.
pub fn engine_priority(band: i32) -> fliks_engine_core::api::JobPriority {
    use fliks_engine_core::api::JobPriority;
    if band >= band::USER {
        JobPriority::High
    } else if band >= band::NORMAL {
        JobPriority::Normal
    } else {
        JobPriority::Low
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaskState {
    Queued,
    Running,
    Paused,
    Done,
    Failed,
    Cancelled,
    Skipped,
}

impl TaskState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Paused => "paused",
            Self::Done => "done",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
            Self::Skipped => "skipped",
        }
    }

    pub fn is_active(self) -> bool {
        matches!(self, Self::Queued | Self::Running | Self::Paused)
    }
}

impl TryFrom<String> for TaskState {
    type Error = String;

    fn try_from(s: String) -> Result<Self, String> {
        Ok(match s.as_str() {
            "queued" => Self::Queued,
            "running" => Self::Running,
            "paused" => Self::Paused,
            "done" => Self::Done,
            "failed" => Self::Failed,
            "cancelled" => Self::Cancelled,
            "skipped" => Self::Skipped,
            _ => return Err(format!("unknown task state {s}")),
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OriginKind {
    Scheduled,
    Manual,
    Download,
    Library,
    Playback,
    Boot,
    System,
    Watch,
}

impl OriginKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Scheduled => "scheduled",
            Self::Manual => "manual",
            Self::Download => "download",
            Self::Library => "library",
            Self::Playback => "playback",
            Self::Boot => "boot",
            Self::System => "system",
            Self::Watch => "watch",
        }
    }
}

impl TryFrom<String> for OriginKind {
    type Error = String;

    fn try_from(s: String) -> Result<Self, String> {
        Ok(match s.as_str() {
            "scheduled" => Self::Scheduled,
            "manual" => Self::Manual,
            "download" => Self::Download,
            "library" => Self::Library,
            "playback" => Self::Playback,
            "boot" => Self::Boot,
            "system" => Self::System,
            "watch" => Self::Watch,
            _ => return Err(format!("unknown origin kind {s}")),
        })
    }
}

/// Why a task exists; children inherit their root's.
#[derive(Debug, Clone, PartialEq)]
pub struct Origin {
    pub kind: OriginKind,
    pub user_id: Option<i32>,
    pub reference: Option<Value>,
}

impl Origin {
    pub fn new(kind: OriginKind) -> Self {
        Self {
            kind,
            user_id: None,
            reference: None,
        }
    }

    pub fn scheduled() -> Self {
        Self::new(OriginKind::Scheduled)
    }

    pub fn system() -> Self {
        Self::new(OriginKind::System)
    }

    pub fn boot() -> Self {
        Self::new(OriginKind::Boot)
    }

    pub fn manual(user: Option<i32>) -> Self {
        Self {
            user_id: user,
            ..Self::new(OriginKind::Manual)
        }
    }

    pub fn with_ref(mut self, reference: Value) -> Self {
        self.reference = Some(reference);
        self
    }

    /// Marks the task as one `/api/commands` and the `command.*` events never list.
    pub fn unlisted(mut self) -> Self {
        let mut r = match self.reference.take() {
            Some(Value::Object(o)) => o,
            _ => Map::new(),
        };
        r.insert(UNLISTED_REF.into(), json!(true));
        self.reference = Some(Value::Object(r));
        self
    }

    pub fn retry_of(user: Option<i32>, id: i64) -> Self {
        Self::manual(user).with_ref(json!({"retryOf": id}))
    }
}

/// A task to insert; `kind` names an entry of the registry.
#[derive(Debug, Clone)]
pub struct NewTask {
    pub kind: String,
    pub parent: Option<i64>,
    pub media_id: Option<i32>,
    pub media_file_id: Option<i32>,
    pub subject: Option<Value>,
    pub label: Option<Value>,
    pub payload: Value,
    /// `None` takes the kind's default band.
    pub priority: Option<i32>,
    /// Ignored for a child: it takes its parent's.
    pub origin: Origin,
    pub not_before: Option<DateTime<Utc>>,
    pub exempt: bool,
    pub after: Vec<i64>,
    pub requires: Vec<i64>,
}

impl NewTask {
    pub fn new(kind: impl Into<String>) -> Self {
        Self {
            kind: kind.into(),
            parent: None,
            media_id: None,
            media_file_id: None,
            subject: None,
            label: None,
            payload: json!({}),
            priority: None,
            origin: Origin::system(),
            not_before: None,
            exempt: false,
            after: vec![],
            requires: vec![],
        }
    }

    pub fn parent(mut self, id: i64) -> Self {
        self.parent = Some(id);
        self
    }

    pub fn media(mut self, media_id: i32, media_file_id: Option<i32>) -> Self {
        self.media_id = Some(media_id);
        self.media_file_id = media_file_id;
        self
    }

    pub fn subject(mut self, subject: Value) -> Self {
        self.subject = Some(subject);
        self
    }

    pub fn payload(mut self, payload: Value) -> Self {
        self.payload = payload;
        self
    }

    pub fn priority(mut self, band: i32) -> Self {
        self.priority = Some(band);
        self
    }

    pub fn origin(mut self, origin: Origin) -> Self {
        self.origin = origin;
        self
    }

    pub fn not_before(mut self, at: DateTime<Utc>) -> Self {
        self.not_before = Some(at);
        self
    }

    pub fn exempt(mut self) -> Self {
        self.exempt = true;
        self
    }

    pub fn after(mut self, id: i64) -> Self {
        self.after.push(id);
        self
    }

    pub fn requires(mut self, id: i64) -> Self {
        self.requires.push(id);
        self
    }
}

/// Every column of `tasks`.
#[derive(Debug, Clone, FromRow)]
pub struct TaskRow {
    pub id: i64,
    #[sqlx(rename = "parentId")]
    pub parent_id: Option<i64>,
    #[sqlx(rename = "rootId")]
    pub root_id: i64,
    pub kind: String,
    pub lane: String,
    #[sqlx(rename = "dedupeKey")]
    pub dedupe_key: Option<String>,
    pub payload: Value,
    #[sqlx(rename = "mediaId")]
    pub media_id: Option<i32>,
    #[sqlx(rename = "mediaFileId")]
    pub media_file_id: Option<i32>,
    pub subject: Option<Value>,
    pub label: Option<Value>,
    #[sqlx(try_from = "String")]
    pub state: TaskState,
    pub phase: Option<String>,
    pub priority: i32,
    pub position: i64,
    #[sqlx(rename = "notBefore")]
    pub not_before: DateTime<Utc>,
    pub attempt: i32,
    #[sqlx(rename = "rerunRequested")]
    pub rerun_requested: bool,
    pub exempt: bool,
    pub recoveries: i16,
    #[sqlx(rename = "retriedBy")]
    pub retried_by: Option<i64>,
    #[sqlx(rename = "engineJobId")]
    pub engine_job_id: Option<String>,
    #[sqlx(rename = "originKind", try_from = "String")]
    pub origin_kind: OriginKind,
    #[sqlx(rename = "originUserId")]
    pub origin_user_id: Option<i32>,
    #[sqlx(rename = "originRef")]
    pub origin_ref: Option<Value>,
    #[sqlx(rename = "stoppedBy")]
    pub stopped_by: Option<i32>,
    pub error: Option<Value>,
    pub result: Option<Value>,
    #[sqlx(rename = "createdAt")]
    pub created_at: DateTime<Utc>,
    #[sqlx(rename = "startedAt")]
    pub started_at: Option<DateTime<Utc>>,
    #[sqlx(rename = "endedAt")]
    pub ended_at: Option<DateTime<Utc>>,
    #[sqlx(rename = "updatedAt")]
    pub updated_at: DateTime<Utc>,
}

/// The `originRef` key of a task the 7.4.0 code never listed as a command: an item of a bulk job, a synchronous
/// route's task.
pub const UNLISTED_REF: &str = "unlisted";

impl TaskRow {
    /// Neither projected in `/api/commands` nor announced by `command.*`.
    pub fn unlisted(&self) -> bool {
        self.origin_ref
            .as_ref()
            .is_some_and(|r| r.get(UNLISTED_REF).is_some())
    }

    pub fn is_root(&self) -> bool {
        self.parent_id.is_none()
    }

    pub fn origin(&self) -> Origin {
        Origin {
            kind: self.origin_kind,
            user_id: self.origin_user_id,
            reference: self.origin_ref.clone(),
        }
    }

    /// The task a retry or a rerun creates: same work, fresh row.
    pub fn again(&self, origin: Origin, parent: Option<i64>) -> NewTask {
        NewTask {
            kind: self.kind.clone(),
            parent,
            media_id: self.media_id,
            media_file_id: self.media_file_id,
            subject: self.subject.clone(),
            label: self.label.clone(),
            payload: self.payload.clone(),
            priority: Some(self.priority),
            origin,
            not_before: None,
            exempt: false,
            after: vec![],
            requires: vec![],
        }
    }
}

/// `{"key": ..}`, the shape of `error` and of every translated reason.
pub fn key(key: &str) -> Value {
    json!({ "key": key })
}
