//! What each session plays, as transitions (`presence.md` rule 29).
use super::{LiveSession, now_ms};
use crate::events::event::PlayState;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Started,
    Paused,
    Completed,
    Stopped,
}

/// The item a session plays, with the last position it was seen at.
#[derive(Debug, Clone, PartialEq)]
pub struct Play {
    item: i32,
    playing: bool,
    completed: bool,
    position: f64,
    duration: Option<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlayEvent {
    pub change: Change,
    pub session_id: String,
    /// The account the history goes to.
    pub user_id: i32,
    pub item_id: i32,
    pub position: f64,
    pub duration: Option<f64>,
    pub completed: bool,
    pub at_ms: f64,
}

impl LiveSession {
    fn play_event(&self, change: Change, p: &Play) -> Option<PlayEvent> {
        Some(PlayEvent {
            change,
            session_id: self.session_id.clone(),
            user_id: self.attributed_user_id.or(self.user_id)?,
            item_id: p.item,
            position: p.position,
            duration: p.duration,
            completed: p.completed,
            at_ms: now_ms(),
        })
    }

    /// The transitions the beat just applied makes: the end of another item's play, then a start or a pause.
    pub(super) fn step(&mut self) -> Vec<PlayEvent> {
        let Some(item) = self.item_id else {
            return vec![];
        };
        let mut out = vec![];
        if self.play.as_ref().is_some_and(|p| p.item != item) {
            out.extend(self.leave());
        }
        let was = self.play.as_ref().map(|p| p.playing);
        let playing = match self.state {
            PlayState::Playing => true,
            PlayState::Paused => false,
            _ => was.unwrap_or(false),
        };
        if was.is_none() && !playing {
            return out;
        }
        let play = Play {
            item,
            playing,
            completed: self.play.as_ref().is_some_and(|p| p.completed),
            position: self.position,
            duration: self.duration,
        };
        if was != Some(playing) {
            let change = if playing {
                Change::Started
            } else {
                Change::Paused
            };
            out.extend(self.play_event(change, &play));
        }
        self.play = Some(play);
        out
    }

    pub(super) fn finish(&mut self, item: i32) -> Option<PlayEvent> {
        let p = self
            .play
            .as_mut()
            .filter(|p| p.item == item && !p.completed)?;
        p.completed = true;
        let p = p.clone();
        self.play_event(Change::Completed, &p)
    }

    pub(super) fn leave(&mut self) -> Option<PlayEvent> {
        let p = self.play.take()?;
        self.play_event(Change::Stopped, &p)
    }
}
