//! Live plays (plugins.md rule 86): the `playback.*` events of the users who linked this plugin, with the scope
//! `playback:live`. Delivery is at most once; `watched::list` stays the record of what was watched.
use serde::Deserialize;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    /// A play starts or resumes.
    Started,
    Paused,
    /// Fliks logged the play as watched.
    Completed,
    Stopped,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Id {
    pub provider: String,
    pub value: String,
}

/// `group` is the season or the disc, `number` the episode, the track or the issue.
#[derive(Debug, Clone, PartialEq, Deserialize)]
pub struct Unit {
    pub group: Option<u32>,
    pub number: Option<f64>,
    pub label: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LivePlay {
    pub user_id: u32,
    pub session_id: String,
    pub kind: String,
    /// The ids of the work.
    pub ids: Vec<Id>,
    /// The ids of the item itself.
    pub item_ids: Vec<Id>,
    pub unit: Option<Unit>,
    pub position_seconds: f64,
    pub duration_seconds: Option<f64>,
    /// This session already completed the item.
    pub completed: bool,
    pub at_ms: i64,
}

/// The live play an `event` call carries; `None` for any other event.
pub fn parse(name: &str, payload: &str) -> Option<(Change, LivePlay)> {
    let change = match name {
        "playback.started" => Change::Started,
        "playback.paused" => Change::Paused,
        "playback.completed" => Change::Completed,
        "playback.stopped" => Change::Stopped,
        _ => return None,
    };
    Some((change, serde_json::from_str(payload).ok()?))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_live_play_is_read_and_another_event_is_not() {
        let p = r#"{"type":"playback.paused","userId":7,"sessionId":"s","kind":"series",
            "ids":[{"provider":"tmdb","value":"1"}],"itemIds":[],"unit":{"group":1,"number":2.0,"label":null},
            "positionSeconds":3.5,"durationSeconds":null,"completed":false,"atMs":9}"#;
        let (change, play) = parse("playback.paused", p).unwrap();
        assert_eq!((change, play.user_id, play.at_ms), (Change::Paused, 7, 9));
        assert_eq!(play.unit.unwrap().number, Some(2.0));
        assert!(parse("media.added", p).is_none());
    }
}
