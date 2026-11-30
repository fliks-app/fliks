import { describe, it, expect, vi } from 'vitest';
import { imageUrlWithSize, withAuthedImageToken } from './resolve-url.pipe';

/**
 * Stored artwork URLs carry a `?v=<content hash>` so a re-identified media does
 * not keep serving the old bytes out of the HTTP cache, the service worker or
 * the native image cache — all three key on the URL.
 */
describe('imageUrlWithSize', () => {
  it('VERDICT: keeps the version and adds the size as a second parameter', () => {
    expect(imageUrlWithSize('/api/images/media/795/poster?v=1a2b3c4d', 'thumb', false)).toBe(
      '/api/images/media/795/poster?v=1a2b3c4d&size=thumb',
    );
  });

  it('keeps the key segment of a keyed URL and appends the size after it', () => {
    expect(imageUrlWithSize('/api/images/media/795/poster/AbC_-123456789012345?v=1a2b3c4d', 'thumb', true)).toBe(
      '/api/images/media/795/poster/AbC_-123456789012345?v=1a2b3c4d&size=thumb',
    );
    expect(imageUrlWithSize('/api/images/person/5/AbC_-123456789012345', 'medium', false)).toBe(
      '/api/images/person/5/AbC_-123456789012345?size=medium',
    );
  });

  it('treats a keyed provider URL as a stored image, never rewritten to the proxy', () => {
    expect(imageUrlWithSize('/api/images/remote/AbC_-123456789012345/aHR0cHM6Ly94', 'thumb', true)).toBe(
      '/api/images/remote/AbC_-123456789012345/aHR0cHM6Ly94?size=thumb',
    );
  });

  it('starts the query string when the URL has none', () => {
    expect(imageUrlWithSize('/api/images/media/795/poster', 'medium', false)).toBe(
      '/api/images/media/795/poster?size=medium',
    );
  });

  it('sends provider artwork through the server proxy at the asked size', () => {
    const remote = 'https://covers.example.org/b/id/1-L.jpg?a=1&b=2';
    expect(imageUrlWithSize(remote, 'thumb', true)).toBe(
      `/api/images/remote?url=${encodeURIComponent(remote)}&size=thumb`,
    );
    expect(imageUrlWithSize('/api/images/media/795/poster', 'thumb', true)).toBe('/api/images/media/795/poster?size=thumb');
  });

  it('leaves a remote URL alone for a server without the proxy', () => {
    const remote = 'https://image.tmdb.org/t/p/w500/x.jpg';
    expect(imageUrlWithSize(remote, 'thumb', false)).toBe(remote);
  });

  it('picks a TMDB width for an original backdrop, keeping original for full', () => {
    const backdrop = 'https://image.tmdb.org/t/p/original/x.jpg';
    expect(imageUrlWithSize(backdrop, 'medium', false)).toBe('https://image.tmdb.org/t/p/w1280/x.jpg');
    expect(imageUrlWithSize(backdrop, 'full', false)).toBe(backdrop);
  });

  it('sizes a TMDB thumb by the pixel ratio', () => {
    const backdrop = 'https://image.tmdb.org/t/p/original/x.jpg';
    vi.stubGlobal('devicePixelRatio', 1.5);
    expect(imageUrlWithSize(backdrop, 'thumb', false)).toBe('https://image.tmdb.org/t/p/w342/x.jpg');
    vi.stubGlobal('devicePixelRatio', 2);
    expect(imageUrlWithSize(backdrop, 'thumb', false)).toBe('https://image.tmdb.org/t/p/w500/x.jpg');
    vi.unstubAllGlobals();
  });

  it('also appends the size to a Live TV channel logo URL', () => {
    expect(imageUrlWithSize('/api/livetv/channels/12/logo', 'thumb', false)).toBe(
      '/api/livetv/channels/12/logo?size=thumb',
    );
  });
});

/**
 * A channel logo can belong to a restricted group, so — unlike every other
 * local image — its route requires an authenticated caller. A native/TV
 * client fetches it cross-origin and can't attach a header, so the token
 * rides in the query, same as an HLS segment URL.
 */
describe('withAuthedImageToken', () => {
  it('appends the token to a Live TV channel logo URL', () => {
    expect(withAuthedImageToken('/api/livetv/channels/12/logo', 'tok')).toBe(
      '/api/livetv/channels/12/logo?token=tok',
    );
  });

  it('appends after an existing query string', () => {
    expect(withAuthedImageToken('/api/livetv/channels/12/logo?size=thumb', 'tok')).toBe(
      '/api/livetv/channels/12/logo?size=thumb&token=tok',
    );
  });

  it('appends the token to an orphan cover URL', () => {
    expect(withAuthedImageToken('/api/imports/orphans/cover?path=%2Fb.epub', 'tok')).toBe(
      '/api/imports/orphans/cover?path=%2Fb.epub&token=tok',
    );
  });

  it('leaves a non-logo URL alone', () => {
    expect(withAuthedImageToken('/api/images/media/795/poster', 'tok')).toBe(
      '/api/images/media/795/poster',
    );
  });

  it('leaves the URL alone when there is no token', () => {
    expect(withAuthedImageToken('/api/livetv/channels/12/logo', null)).toBe(
      '/api/livetv/channels/12/logo',
    );
  });
});
