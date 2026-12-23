import { describe, expect, it } from 'vitest';
import type { DownloadTask } from './download-cache.service';
import { DOWNLOAD_STATUSES, describeStatus, heldStatus, isActive, isPausable, isTransferring, normalizeStatus, nothingStartedKey } from './download-status';

describe('download status', () => {
  it('maps the statuses saved before the union onto it', () => {
    expect(normalizeStatus('transcoding')).toBe('preparing');
    expect(normalizeStatus('pending')).toBe('preparing');
    for (const s of DOWNLOAD_STATUSES) expect(normalizeStatus(s)).toBe(s);
  });

  it('reads an unknown status as failed so the row stays deletable', () => {
    expect(normalizeStatus('bogus')).toBe('failed');
    expect(normalizeStatus(undefined)).toBe('failed');
  });

  it('classifies every status', () => {
    expect(DOWNLOAD_STATUSES.filter(isActive)).toEqual(['preparing', 'queued', 'downloading', 'paused', 'waiting_wifi', 'waiting_network']);
    // A wait for the network is pausable: the pause is what keeps it from resuming by itself.
    expect(DOWNLOAD_STATUSES.filter(isPausable)).toEqual(['preparing', 'queued', 'downloading', 'waiting_network']);
    expect(DOWNLOAD_STATUSES.filter(isTransferring)).toEqual(['preparing', 'downloading']);
  });

  it('names the held states a native event can report', () => {
    expect(heldStatus('paused')).toBe('paused');
    expect(heldStatus('waiting_wifi')).toBe('waiting_wifi');
    expect(heldStatus('queued')).toBe('queued');
    expect(heldStatus('downloading')).toBeNull();
  });

  it('names an all-on-device batch apart from the other no-ops', () => {
    expect(nothingStartedKey(3, 3)).toBe('downloads.already_downloaded');
    expect(nothingStartedKey(1, 3)).toBe('downloads.nothing_new');
    expect(nothingStartedKey(0, 0)).toBe('downloads.nothing_new');
  });
});

describe('describeStatus', () => {
  const task = (status: DownloadTask['status'], change: Partial<DownloadTask> = {}) =>
    ({ id: 1, status, progress: 10, ...change }) as DownloadTask;
  const actions = (t: DownloadTask, online = true) => describeStatus(t, online).actions;

  it('offers play while a video downloads: from the server online, else from the part on the device', () => {
    expect(actions(task('downloading'))).toContain('play');
    expect(actions(task('downloading'), false)).not.toContain('play');
    expect(actions(task('downloading', { playableUntilS: 60 }), false)).toContain('play');
    expect(actions(task('downloading', { book: {} as DownloadTask['book'] }))).toEqual(['remove']);
    expect(actions(task('failed'))).toEqual(['retry', 'remove']);
  });

  it('gives each held state its own way out', () => {
    expect(actions(task('paused'), false)).toEqual(['resume', 'remove']);
    expect(actions(task('waiting_wifi'), false)).toEqual(['mobile_data', 'remove']);
    expect(actions(task('waiting_network'), false)).toEqual(['pause', 'remove']);
  });

  it('says what a waiting download waits for', () => {
    expect(describeStatus(task('waiting_network'), false).labelKey).toBe('downloads.waiting_connection');
    expect(describeStatus(task('waiting_network'), true).labelKey).toBe('downloads.waiting_server');
  });

  it('gives the reason of a failure only when the platform said one', () => {
    expect(describeStatus(task('failed', { failure: 'refused' }), true).reasonKey).toBe('downloads.failure_refused');
    expect(describeStatus(task('failed', { failure: 'unknown' }), true).reasonKey).toBeNull();
  });
});
