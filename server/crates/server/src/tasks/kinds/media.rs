//! The media family (UAM): engine jobs of a file, per-media passes and moves. Each part lives in `media/`.
use super::Kind;

mod markers;
mod metadata;
mod rescan;
mod stream;

pub fn kinds() -> Vec<Kind> {
    [
        stream::kinds(),
        rescan::kinds(),
        markers::kinds(),
        metadata::kinds(),
    ]
    .concat()
}
