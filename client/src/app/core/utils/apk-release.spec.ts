import { describe, expect, it } from 'vitest';
import { pickApkRelease, type GithubRelease } from './apk-release';

const rel = (tag: string, o: Partial<GithubRelease> = {}, apk = true): GithubRelease => ({
  tag_name: tag,
  body: 'notes',
  html_url: `https://github.com/fliks-app/fliks/releases/tag/${tag}`,
  published_at: '2026-01-01T00:00:00Z',
  draft: false,
  prerelease: false,
  assets: apk
    ? [
        { name: 'android-version.json', browser_download_url: 'https://x/android-version.json' },
        { name: `Fliks-${tag.slice(1)}.apk`, browser_download_url: `https://x/Fliks-${tag.slice(1)}.apk` },
      ]
    : [],
  ...o,
});

describe('pickApkRelease', () => {
  it('returns the newest release with an APK when it is newer', () => {
    expect(pickApkRelease([rel('v7.5.0'), rel('v7.4.0')], '7.4.0')?.apkUrl).toBe('https://x/Fliks-7.5.0.apk');
  });

  it('points at the Android notes when the release carries them', () => {
    const r = rel('v7.5.0');
    expect(pickApkRelease([r], '7.4.0')?.notesUrl).toBeNull();
    r.assets.push({ name: 'android-release-notes.md', browser_download_url: 'https://x/notes.md' });
    expect(pickApkRelease([r], '7.4.0')?.notesUrl).toBe('https://x/notes.md');
  });

  it('is null when already up to date', () => {
    expect(pickApkRelease([rel('v7.4.0')], '7.4.0')).toBeNull();
  });

  it('skips drafts and releases whose APK is not attached yet', () => {
    const r = [rel('v7.6.0', { draft: true }), rel('v7.5.0', {}, false), rel('v7.4.1')];
    expect(pickApkRelease(r, '7.4.0')?.version).toBe('7.4.1');
  });

  it('ignores pre-releases on a stable build, follows them on a pre-release build', () => {
    const r = [rel('v7.5.0-beta.1', { prerelease: true }), rel('v7.4.0')];
    expect(pickApkRelease(r, '7.4.0')).toBeNull();
    expect(pickApkRelease(r, '7.4.0-beta.2')?.version).toBe('7.5.0-beta.1');
  });
});
