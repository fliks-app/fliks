// Shared by every backend. An option must be runtime-settable: libmpv players apply it after start.
// Buffering mirrors the web (Shaka) player; cache-secs is the forward time cap, else unbounded with cache=yes.

// Network errors too: a slow transcode can fail in transport, not with 4xx/5xx. `%7%` escapes the comma.
// Set twice below: lavf opens the URL only for hls, mpv's stream layer opens every other input.
const RECONNECT =
  'reconnect=1,reconnect_streamed=1,reconnect_on_network_error=1,reconnect_on_http_error=%7%4xx,5xx,reconnect_delay_max=5';

export const MPV_STREAM_OPTIONS: readonly (readonly [name: string, value: string])[] = [
  // mpv 0.41 defaults to off; a pinned server whose certificate FFmpeg cannot check opts out per file.
  ['tls-verify', 'yes'],
  ['cache', 'yes'],
  ['cache-secs', '30'],
  ['demuxer-readahead-secs', '30'],
  ['demuxer-max-bytes', '256MiB'],
  ['demuxer-max-back-bytes', '96MiB'],
  ['cache-pause-wait', '1'],
  // hls: the manifest is demuxer-opened.
  ['demuxer-lavf-o', RECONNECT],
  // Direct play: mpv's stream layer opens the URL, so this is the one that applies.
  // timeout (µs) fails a read on a connection dropped silently during a long pause, so it reconnects. Not
  // rw_timeout: mpv sets the socket's `timeout` from --network-timeout (60 s), which overrides it.
  ['stream-lavf-o', `${RECONNECT},timeout=10000000`],
];
