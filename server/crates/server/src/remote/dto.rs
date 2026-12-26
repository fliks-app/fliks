//! Request bodies (`remote/dto/*.ts`); an optional field accepts `null` like `@IsOptional()`.
use crate::{
    events::{
        Num,
        event::{EnqueueAt, Queue, RemoteAction, RemoteKey, Repeat, ScreenField, StemMode},
    },
    http::AppError,
};
use fliks_domain::media::kind::MediaKind;
use serde::{Deserialize, Deserializer};

/// Most names a polled target declares in `actions`.
const ACTIONS_MAX: usize = 32;

/// Longest reason a target gives for refusing a command (`lastCmdRefused`, `refused`).
pub const REFUSAL_MAX: usize = 64;

/// Longest id and text of a TV's field (`remote.md` rule 21f).
const FIELD_ID_MAX: usize = 64;
const FIELD_TEXT_MAX: usize = 512;

/// Most items a queue carries (`remote.md` rule 35).
pub const QUEUE_MAX: usize = 500;

fn nullable<'de, D: Deserializer<'de>, T: Deserialize<'de>>(
    d: D,
) -> Result<Option<Option<T>>, D::Error> {
    Option::<T>::deserialize(d).map(Some)
}

/// JS `String.length` counts UTF-16 units.
fn too_long(field: &str, v: &str, max: usize) -> Option<String> {
    (v.encode_utf16().count() > max)
        .then(|| format!("{field} must be shorter than or equal to {max} characters"))
}

fn fail(errors: Vec<String>) -> Result<(), AppError> {
    if errors.is_empty() {
        Ok(())
    } else {
        Err(AppError::bad_request(errors))
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Register {
    pub device_id: String,
    pub name: Option<String>,
    pub form_factor: Option<String>,
    pub actions: Option<Vec<String>>,
}

impl Register {
    pub fn validate(&self) -> Result<(), AppError> {
        let opt = |f, v: &Option<String>, max| v.as_deref().and_then(|v| too_long(f, v, max));
        fail(
            [
                too_long("deviceId", &self.device_id, 128),
                opt("name", &self.name, 128),
                opt("formFactor", &self.form_factor, 32),
                self.actions
                    .as_ref()
                    .filter(|a| a.len() > ACTIONS_MAX || a.iter().any(|a| a.len() > 16))
                    .map(|_| "actions must be a short list of short names".to_owned()),
            ]
            .into_iter()
            .flatten()
            .collect(),
        )
    }
}

/// The answer of a target with no playback session to a command it received.
#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Ack {
    pub target_id: String,
    pub cmd_id: String,
    /// Why the command was not applied; absent when it was.
    pub refused: Option<String>,
}

impl Ack {
    pub fn validate(&self) -> Result<(), AppError> {
        fail(
            [
                too_long("targetId", &self.target_id, 160),
                too_long("cmdId", &self.cmd_id, 64),
                self.refused
                    .as_deref()
                    .and_then(|r| too_long("refused", r, REFUSAL_MAX)),
            ]
            .into_iter()
            .flatten()
            .collect(),
        )
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct ScreenReport {
    pub target_id: String,
    pub active: bool,
    pub field: Option<ScreenField>,
}

impl ScreenReport {
    pub fn validate(&self) -> Result<(), AppError> {
        let mut e = Vec::from_iter(too_long("targetId", &self.target_id, 160));
        if let Some(f) = &self.field {
            e.extend(too_long("field.id", &f.id, FIELD_ID_MAX));
            if let Some(text) = &f.text {
                e.extend(too_long("field.text", text, FIELD_TEXT_MAX));
                if f.secret {
                    e.push("field.text must be null when the field is secret".into());
                }
            }
        }
        fail(e)
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct CreateCode {
    pub device_id: String,
    pub device_name: String,
}

impl CreateCode {
    pub fn validate(&self) -> Result<(), AppError> {
        fail(
            [
                too_long("deviceId", &self.device_id, 128),
                too_long("deviceName", &self.device_name, 80),
            ]
            .into_iter()
            .flatten()
            .collect(),
        )
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Claim {
    pub code: String,
}

impl Claim {
    pub fn validate(&self) -> Result<(), AppError> {
        match self.code.encode_utf16().count() {
            4..=12 => Ok(()),
            _ => fail(vec![
                "code must be longer than or equal to 4 characters".into(),
            ]),
        }
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
pub struct Command {
    pub action: RemoteAction,
    pub media_id: Option<i64>,
    pub media_type: Option<MediaKind>,
    pub media_file_id: Option<i64>,
    pub episode_id: Option<i64>,
    pub item_id: Option<i64>,
    pub position_seconds: Option<Num>,
    pub level: Option<Num>,
    pub muted: Option<bool>,
    pub track_id: Option<String>,
    #[serde(default, deserialize_with = "nullable")]
    pub subtitle_id: Option<Option<String>>,
    pub quality_id: Option<String>,
    pub paused: Option<bool>,
    pub by_target_id: Option<String>,
    pub queue: Option<Queue>,
    pub shuffle: Option<bool>,
    pub repeat: Option<Repeat>,
    pub kind: Option<MediaKind>,
    pub item_ids: Option<Vec<i64>>,
    #[serde(rename = "where")]
    pub position: Option<EnqueueAt>,
    pub stem_mode: Option<StemMode>,
    pub pitch: Option<i64>,
    pub stage: Option<bool>,
    pub key: Option<RemoteKey>,
    pub field_id: Option<String>,
    pub text: Option<String>,
    pub submit: Option<bool>,
}

impl Command {
    pub fn validate(&self) -> Result<(), AppError> {
        let mut e = vec![];
        if self.position_seconds.is_some_and(|n| n.0 < 0.0) {
            e.push("positionSeconds must not be less than 0".to_owned());
        }
        match self.level {
            Some(n) if n.0 < 0.0 => e.push("level must not be less than 0".into()),
            Some(n) if n.0 > 1.0 => e.push("level must not be greater than 1".into()),
            _ => {}
        }
        if let Some(q) = &self.queue {
            if q.item_ids.len() > QUEUE_MAX {
                e.push(format!(
                    "queue.itemIds must contain no more than {QUEUE_MAX} elements"
                ));
            }
            let past_end = !q.item_ids.is_empty() && q.index >= q.item_ids.len() as i64;
            if q.index < 0 {
                e.push("queue.index must not be less than 0".into());
            } else if past_end {
                e.push("queue.index must be lower than the number of items".into());
            }
        }
        if self.item_ids.as_ref().is_some_and(|i| i.len() > QUEUE_MAX) {
            e.push(format!(
                "itemIds must contain no more than {QUEUE_MAX} elements"
            ));
        }
        if self.action == RemoteAction::Enqueue {
            if self.item_ids.as_ref().is_none_or(|i| i.is_empty()) {
                e.push("itemIds must contain at least 1 elements".into());
            }
            if self.position.is_none() {
                e.push("where must be one of the following values: next, last".into());
            }
        }
        if self.pitch.is_some_and(|p| !(-12..=12).contains(&p)) {
            e.push("pitch must be between -12 and 12".into());
        }
        if self.action == RemoteAction::Karaoke
            && self.stem_mode.is_none()
            && self.level.is_none()
            && self.pitch.is_none()
            && self.stage.is_none()
        {
            e.push("karaoke needs stemMode, level, pitch or stage".into());
        }
        if self.action == RemoteAction::Key && self.key.is_none() {
            e.push("key must be a button of the remote".into());
        }
        if self.action == RemoteAction::Text && (self.field_id.is_none() || self.text.is_none()) {
            e.push("text needs fieldId and text".into());
        }
        let field_id = self.field_id.as_deref().unwrap_or_default();
        e.extend(too_long("fieldId", field_id, FIELD_ID_MAX));
        let text = self.text.as_deref().unwrap_or_default();
        e.extend(too_long("text", text, FIELD_TEXT_MAX));
        fail(e)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn check(v: serde_json::Value) -> bool {
        serde_json::from_value::<Command>(v)
            .unwrap()
            .validate()
            .is_ok()
    }

    #[test]
    fn a_karaoke_needs_one_field_and_a_pitch_within_an_octave() {
        assert!(check(json!({"action":"karaoke","stemMode":"guide"})));
        assert!(check(json!({"action":"karaoke","level":0.4})));
        assert!(check(json!({"action":"karaoke","pitch":-12})));
        assert!(check(json!({"action":"karaoke","stage":true})));
        assert!(!check(json!({"action":"karaoke"})));
        assert!(!check(json!({"action":"karaoke","pitch":13})));
        assert!(!check(json!({"action":"karaoke","level":1.5})));
        let bad = |v| serde_json::from_value::<Command>(v).is_err();
        assert!(bad(json!({"action":"karaoke","stemMode":"vocals"})));
        assert!(bad(json!({"action":"karaoke","pitch":1.5})));
        assert!(bad(json!({"action":"karaoke","stage":"y"})));
    }

    #[test]
    fn a_key_and_a_text_need_their_fields() {
        assert!(check(json!({"action":"key","key":"volume_up"})));
        assert!(!check(json!({"action":"key"})));
        assert!(serde_json::from_value::<Command>(json!({"action":"key","key":"power"})).is_err());
        let text = |t: &str| json!({"action":"text","fieldId":"f","text":t,"submit":true});
        assert!(check(text("")));
        assert!(!check(text(&"x".repeat(FIELD_TEXT_MAX + 1))));
        assert!(!check(json!({"action":"text","text":"a"})));
    }

    #[test]
    fn an_enqueue_needs_its_tracks_and_where_and_at_most_the_queue_cap() {
        assert!(check(
            json!({"action":"enqueue","itemIds":[1,2],"where":"next"})
        ));
        assert!(!check(json!({"action":"enqueue","itemIds":[1]})));
        assert!(!check(
            json!({"action":"enqueue","itemIds":[],"where":"last"})
        ));
        let many: Vec<i64> = (0..=QUEUE_MAX as i64).collect();
        assert!(!check(
            json!({"action":"enqueue","itemIds":many,"where":"last"})
        ));
    }
}
