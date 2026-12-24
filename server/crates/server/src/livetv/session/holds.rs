//! The holds of recordings (`livetv-recordings.md`): the same count as viewers', never a second one.
use super::*;

/// Whether a running feed could serve `s`: playlists and other protocols keep a connection of their own.
fn shareable(s: &HStream) -> bool {
    let path = s.url.split(['?', '#']).next().unwrap_or_default();
    s.url.starts_with("http")
        && !path.ends_with(".m3u8")
        && s.probed_container.as_deref() != Some("hls")
}

fn same_request(a: &HStream, b: &HStream) -> bool {
    upstream(a, false).url == upstream(b, false).url
        && upstream(a, false).headers == upstream(b, false).headers
}

impl Inner {
    /// Whether an open connection already reads what `s` asks for, so the engine serves it from there.
    pub(super) fn feeds(&self, s: &HStream) -> bool {
        shareable(s)
            && self.holds.values().any(|h| {
                h.connection.is_some() && h.fed_stream().is_some_and(|f| same_request(f, s))
            })
    }

    fn verdicts(&mut self, recording: i32, streams: &[HStream], grace: f64) -> Vec<bool> {
        let now = Instant::now();
        streams
            .iter()
            .map(|s| {
                if self.feeds(s) {
                    return false;
                }
                // The recording's own connections never count against it.
                let on_source = self.connections_without(s.source.id, Some(recording));
                self.releases
                    .verdict(
                        (s.source.id, &s.source.name, Some(s.source.max_streams)),
                        grace,
                        on_source,
                        now,
                        Some(recording),
                    )
                    .is_some()
            })
            .collect()
    }
}

impl Live {
    /// The source a recording's hold sits on.
    pub fn source_of(&self, recording: i32) -> Option<i32> {
        let g = self.lock();
        g.holds
            .values()
            .find(|h| h.recording == Some(recording))
            .map(|h| h.source_id)
    }

    /// Which upstreams of an open recording are at their limit.
    pub fn verdicts(&self, recording: i32, streams: &[HStream], grace: f64) -> Vec<bool> {
        self.lock().verdicts(recording, streams, grace)
    }

    /// Verdict and pending hold in one critical section, replacing any hold the recording had.
    pub fn reserve(
        &self,
        token: &str,
        recording: i32,
        channel_id: i32,
        streams: &[HStream],
        grace: f64,
    ) -> Vec<bool> {
        let mut g = self.lock();
        g.holds.retain(|_, h| h.recording != Some(recording));
        let vetoes = g.verdicts(recording, streams, grace);
        let Some(feeding) = vetoes
            .iter()
            .position(|v| !v)
            .map_or(streams.first(), |i| streams.get(i))
        else {
            return vetoes;
        };
        g.holds.insert(
            token.to_owned(),
            Hold {
                source_id: feeding.source.id,
                channel_id,
                streams: streams.to_vec(),
                fed: None,
                stream: None,
                connection: None,
                pending: true,
                opened_at: now_ms(),
                mode: None,
                owner: None,
                recording: Some(recording),
            },
        );
        vetoes
    }

    /// The engine took the recording: its hold now follows the events.
    pub fn commit(&self, token: &str) {
        if let Some(h) = self.lock().holds.get_mut(token) {
            h.pending = false;
            h.opened_at = now_ms();
        }
    }

    /// Gives back a hold that never reached the engine, without a release grace.
    pub fn forget(&self, token: &str) {
        self.lock().holds.remove(token);
    }

    /// Whether an open connection already reads one of `streams`, so the engine can serve it from there.
    pub fn joinable(&self, streams: &[HStream]) -> bool {
        let g = self.lock();
        streams.iter().any(|s| g.feeds(s))
    }

    /// The connection a recording takes from viewers: on a source of `streams` without a recording, an idle
    /// one first, else the latest opened. Moves the recording's hold there and returns its pipes.
    pub fn take_victim(&self, recording: i32, streams: &[HStream]) -> Option<Vec<String>> {
        let mut g = self.lock();
        let recorded: HashSet<i32> = g
            .holds
            .values()
            .filter(|h| h.recording.is_some() && h.recording != Some(recording))
            .map(|h| h.source_id)
            .collect();
        // Every hold of one connection is one candidate.
        let mut groups: BTreeMap<(i32, String), Vec<(&String, &Hold)>> = BTreeMap::new();
        for (token, h) in &g.holds {
            let usable = streams.iter().any(|s| s.source.id == h.source_id);
            if h.recording.is_none() && !h.pending && usable && !recorded.contains(&h.source_id) {
                let key = h.connection.clone().unwrap_or_else(|| token.clone());
                groups
                    .entry((h.source_id, key))
                    .or_default()
                    .push((token, h));
            }
        }
        let watched = |pipes: &[(&String, &Hold)]| {
            pipes
                .iter()
                .any(|(t, _)| g.viewers.values().any(|v| v.capacity_token == **t))
        };
        let (source, tokens) = groups
            .into_iter()
            .min_by(|(_, a), (_, b)| {
                let opened =
                    |p: &[(&String, &Hold)]| p.iter().map(|x| x.1.opened_at).fold(0.0, f64::max);
                watched(a)
                    .cmp(&watched(b))
                    .then(opened(b).total_cmp(&opened(a)))
            })
            .map(|((source, _), pipes)| {
                (
                    source,
                    pipes.iter().map(|(t, _)| (*t).clone()).collect::<Vec<_>>(),
                )
            })?;
        if let Some(h) = g
            .holds
            .values_mut()
            .find(|h| h.recording == Some(recording))
        {
            h.source_id = source;
        }
        Some(tokens)
    }
}
