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

impl Inner {
    /// One of `streams`' sources that no recording reads, an idle connection first, else the latest opened.
    fn victim(&self, recording: i32, streams: &[HStream]) -> Option<(i32, Vec<String>)> {
        let recorded: HashSet<(i32, String)> = self
            .holds
            .values()
            .filter(|h| h.recording.is_some() && h.recording != Some(recording))
            .filter_map(|h| Some((h.source_id, h.connection.clone()?)))
            .collect();
        // Every hold of one connection is one candidate.
        let mut groups: BTreeMap<(i32, String), Vec<(&String, &Hold)>> = BTreeMap::new();
        for (token, h) in &self.holds {
            let usable = streams.iter().any(|s| s.source.id == h.source_id);
            let key = h.connection.clone().unwrap_or_else(|| token.clone());
            let key = (h.source_id, key);
            let free = !h.pending && !self.ending.contains(token) && !recorded.contains(&key);
            if h.recording.is_none() && usable && free {
                groups.entry(key).or_default().push((token, h));
            }
        }
        let watched = |pipes: &[(&String, &Hold)]| {
            pipes
                .iter()
                .any(|(t, _)| self.viewers.values().any(|v| v.capacity_token == **t))
        };
        let opened = |p: &[(&String, &Hold)]| p.iter().map(|x| x.1.opened_at).fold(0.0, f64::max);
        groups
            .into_iter()
            .min_by(|(_, a), (_, b)| {
                watched(a)
                    .cmp(&watched(b))
                    .then(opened(b).total_cmp(&opened(a)))
            })
            .map(|((source, _), pipes)| {
                (
                    source,
                    pipes.iter().map(|(t, _)| (*t).clone()).collect::<Vec<_>>(),
                )
            })
    }

    /// The stream the engine will read: one a running feed serves, else the first with a free place.
    fn pick<'a>(&self, streams: &'a [HStream], vetoes: &[bool]) -> Option<&'a HStream> {
        streams
            .iter()
            .zip(vetoes)
            .find(|(s, v)| !**v || self.feeds(s))
            .map(|(s, _)| s)
    }
}

impl Live {
    /// The stream of `streams` an open with `vetoes` reads.
    pub fn picked(&self, streams: &[HStream], vetoes: &[bool]) -> Option<i32> {
        self.lock().pick(streams, vetoes).map(|s| s.source.id)
    }

    /// The engine records on `token`: any other hold of the recording is a lost answer's.
    pub fn settle(&self, recording: i32, token: &str) {
        self.lock()
            .holds
            .retain(|t, h| h.recording != Some(recording) || h.pending || t == token);
    }

    /// The upstreams of a recording were replaced.
    pub fn restream(&self, recording: i32, streams: &[HStream]) {
        for h in self.lock().holds.values_mut() {
            if h.recording == Some(recording) {
                h.streams = streams.to_vec();
            }
        }
    }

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

    /// Whether open connections alone fill every upstream: a release in its grace frees itself.
    pub fn held_full(&self, recording: i32, streams: &[HStream]) -> bool {
        let g = self.lock();
        streams.iter().all(|s| {
            let held = g.connections_without(s.source.id, Some(recording));
            usize::try_from(s.source.max_streams).is_ok_and(|max| max > 0 && held >= max)
        })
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
        let Some(feeding) = g.pick(streams, &vetoes).or(streams.first()) else {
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

    /// The sessions watching a pipe, with who watches.
    pub fn watching(&self, token: &str) -> Vec<(String, i32)> {
        self.lock()
            .viewers
            .iter()
            .filter(|(_, v)| v.capacity_token == token)
            .filter_map(|(id, v)| Some((id.to_string(), v.user_id?)))
            .collect()
    }

    /// Whether there is a viewers' connection `take_victim` could give the recording.
    pub fn has_victim(&self, recording: i32, streams: &[HStream]) -> bool {
        self.lock().victim(recording, streams).is_some()
    }

    /// Takes a connection from viewers: moves the recording's hold there and returns its pipes.
    pub fn take_victim(&self, recording: i32, streams: &[HStream]) -> Option<Vec<String>> {
        let mut g = self.lock();
        let (source, tokens) = g.victim(recording, streams)?;
        g.ending.extend(tokens.iter().cloned());
        if let Some(h) = g
            .holds
            .values_mut()
            .find(|h| h.recording == Some(recording))
        {
            h.source_id = source;
        }
        Some(tokens)
    }

    /// The take of `pipes` is over, whether they went or not.
    pub fn took(&self, pipes: &[String]) {
        let mut g = self.lock();
        for p in pipes {
            g.ending.remove(p);
        }
    }

    /// The engine runs only `running`: the holds of the other recordings are closed.
    pub fn keep_recordings(&self, running: &HashSet<i32>) {
        let mut g = self.lock();
        let gone: Vec<String> = g
            .holds
            .iter()
            .filter(|(_, h)| !h.pending && h.recording.is_some_and(|r| !running.contains(&r)))
            .map(|(t, _)| t.clone())
            .collect();
        for token in gone {
            if let Some(h) = g.holds.remove(&token) {
                g.closed(h.source_id, h.connection, h.recording);
            }
        }
    }
}
