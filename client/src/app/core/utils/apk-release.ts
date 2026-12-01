import { compareVersions } from './semver';

export interface GithubRelease {
  tag_name: string;
  body: string | null;
  html_url: string;
  published_at: string | null;
  draft: boolean;
  prerelease: boolean;
  assets: { name: string; browser_download_url: string }[];
}

export interface ApkRelease {
  version: string;
  apkUrl: string;
  /** The full release body, shown when the release carries no Android notes. */
  notes: string | null;
  /** `android-release-notes.md`: the notes of the changes to the Android app only. */
  notesUrl: string | null;
  url: string;
  date: string | null;
}

/** The newest release carrying a sideload APK, when it is newer than `current`; a stable build ignores pre-releases. */
export function pickApkRelease(releases: GithubRelease[], current: string): ApkRelease | null {
  for (const r of releases) {
    if (r.draft || (r.prerelease && !current.includes('-'))) continue;
    const apk = r.assets.find((a) => /^Fliks-.+\.apk$/.test(a.name));
    if (!apk) continue;
    const version = r.tag_name.replace(/^v/, '');
    if (compareVersions(version, current) <= 0) return null;
    const notesUrl = r.assets.find((a) => a.name === 'android-release-notes.md')?.browser_download_url ?? null;
    return { version, apkUrl: apk.browser_download_url, notes: r.body, notesUrl, url: r.html_url, date: r.published_at };
  }
  return null;
}
