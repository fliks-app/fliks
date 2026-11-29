/* Crossfade rules of the receiver: when the fade into the queued track is due and how the two tracks are weighted. */
(function (root) {
  'use strict';

  const MAX_S = 12;
  /** A fade starts within this long after its time, so a seek into the last seconds does not start one. */
  const START_WINDOW_S = 1.5;
  /** The queued track is preloaded this long beyond the fade. */
  const PRELOAD_MARGIN_S = 8;
  const MIN_PRELOAD_S = 15;

  const length = (fadeS) => Math.min(Math.max(+fadeS || 0, 0), MAX_S);

  /** The fade length due at `positionS` of a `durationS` track, 0 when none is: off or past its start; N is at most half the track. */
  function due(fadeS, positionS, durationS) {
    const n = Math.min(length(fadeS), durationS / 2);
    if (!(n > 0)) return 0;
    const left = durationS - positionS;
    return left <= n && left > n - START_WINDOW_S ? n : 0;
  }

  /** Equal-power weights of the outgoing and incoming track at `progress` (0 to 1) of the fade. */
  function gains(progress) {
    const p = (Math.min(Math.max(progress, 0), 1) * Math.PI) / 2;
    return { out: Math.cos(p), in: Math.sin(p) };
  }

  /** `preloadTime` of the queued item, which must be loaded before the fade starts. */
  const preload = (fadeS) => Math.max(MIN_PRELOAD_S, length(fadeS) + PRELOAD_MARGIN_S);

  const api = { due, gains, preload };
  if (typeof module !== 'undefined' && module.exports) module.exports = api;
  else root.FliksCrossfade = api;
})(typeof self !== 'undefined' ? self : this);
