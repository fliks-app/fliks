import { isPlayerUrl, isPublicShareUrl } from './app-urls';

describe('app urls', () => {
  it('names both video players', () => {
    for (const url of ['/watch/1', '/share/watch/1?mediaId=2', '/watch-live/3']) expect(isPlayerUrl(url)).toBe(true);
    for (const url of ['/', '/share', '/movies/1']) expect(isPlayerUrl(url)).toBe(false);
  });

  it('leaves the member entry to the sign-in redirect', () => {
    for (const url of ['/share', '/share?mediaId=1', '/share#abc', '/share/watch/1', '/share/read/2']) expect(isPublicShareUrl(url)).toBe(true);
    for (const url of ['/share/with-me/3', '/shares', '/settings/shares']) expect(isPublicShareUrl(url)).toBe(false);
  });
});
