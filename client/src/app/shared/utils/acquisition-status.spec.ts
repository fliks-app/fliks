import { describe, expect, it } from 'vitest';
import en from '../../../../public/i18n/en.json';
import type { LastSearch, Transfer, TransferKind, UnitAcquisition } from '../../core/services/api/acquisition.model';
import type { DownloadLeaf } from '../../core/services/download-progress.service';
import { icons } from '../icons';
import {
  acquisitionGlyph,
  describeAcquisition,
  needsAttention,
  worthSummary,
  type AcquisitionFormat,
  type AcquisitionInput,
  type AcquisitionScope,
  type AcquisitionState,
  type AcquisitionText,
  type AcquisitionView,
} from './acquisition-status';

const NOW = Date.parse('2026-11-28T12:00:00Z');
const at = (hours: number) => new Date(NOW + hours * 3600_000).toISOString();

const fmt: AcquisitionFormat = {
  when: (iso) => `when:${Math.round((Date.parse(iso) - NOW) / 3600_000)}h`,
  date: (iso) => `date:${iso.slice(0, 10)}`,
  percent: (n) => `${n}%`,
  bytes: (n) => `${n}B`,
  speed: (n) => `${n}B/s`,
  duration: (s) => `${s}s`,
  left: (s) => `${s}s left`,
  reasons: (r) => r.map((x) => `${x.count} ${x.code}`).join(', '),
};

const search = (o: Partial<LastSearch> = {}): LastSearch => ({ at: at(-3), outcome: 'none', found: 0, eligible: 0, rejections: [], nextAt: null, ...o });
const transfer = (kind: TransferKind, hoursAgo = 1): Transfer => ({ kind, at: at(-hoursAgo), queueId: 1 });
const unit = (o: Partial<UnitAcquisition> = {}): UnitAcquisition => ({ lastSearch: null, transfer: null, ...o });
const leaf = (o: Partial<DownloadLeaf> = {}): DownloadLeaf => ({ percent: 45, state: 'active', queueId: 5, ...o });
const input = (o: Partial<AcquisitionInput> = {}): AcquisitionInput => ({ scope: 'title', canGrab: true, canManageQueue: true, canMonitor: true, canEditProfile: true, hasFile: false, monitored: true, unit: null, leaves: [], now: NOW, ...o });
const view = (o: Partial<AcquisitionInput> = {}): AcquisitionView => describeAcquisition(input(o), fmt);
const ids = (v: AcquisitionView) => v.actions.map((a) => a.id);

const flat = new Set<string>();
const collect = (o: Record<string, unknown>, prefix: string) => {
  for (const [k, v] of Object.entries(o)) {
    if (v && typeof v === 'object') collect(v as Record<string, unknown>, `${prefix}${k}.`);
    else flat.add(`${prefix}${k}`);
  }
};
collect(en as Record<string, unknown>, '');

const textExists = (t: AcquisitionText) => (t.count === null ? flat.has(t.key) : flat.has(`${t.key}_one`) && flat.has(`${t.key}_other`));

describe('describeAcquisition: state', () => {
  it('is available with a file and nothing in flight, whatever the history says', () => {
    expect(view({ hasFile: true }).state).toBe('available');
    expect(view({ hasFile: true, unit: unit({ lastSearch: search(), transfer: transfer('failed') }) }).state).toBe('available');
    expect(view({ hasFile: true, leaves: [leaf({ state: 'searching' })] }).state).toBe('available');
    expect(view({ hasFile: true }).chip).toBeNull();
  });

  it('keeps only the chip for a file with an upgrade in flight', () => {
    const v = view({ hasFile: true, leaves: [leaf()], unit: unit({ transfer: transfer('failed') }) });
    expect(v).toMatchObject({ state: 'downloading', compact: true, actions: [], percent: 45 });
    expect(v.chip).toMatchObject({ percent: 45, busy: false });
    expect(view({ hasFile: true, leaves: [leaf({ state: 'importing' })] }).chip?.busy).toBe(true);
  });

  it('never searched: a monitored unit with no event', () => {
    expect(view().state).toBe('never');
    expect(view({ unit: unit() }).state).toBe('never');
  });

  it('unmonitored: not monitored and no transfer in flight, whatever past searches say', () => {
    expect(view({ monitored: false }).state).toBe('unmonitored');
    expect(view({ monitored: false, unit: unit({ lastSearch: search({ found: 4 }) }) }).state).toBe('unmonitored');
  });

  it('upcoming: a future air date, ahead of unmonitored and never, without a detail or a stepper', () => {
    const v = view({ airDate: at(48), monitored: false });
    expect(v).toMatchObject({ state: 'upcoming', detail: null, showStepper: false });
    expect(v.line?.params['date']).toBe(`date:${at(48).slice(0, 10)}`);
    expect(view({ airDate: at(-48) }).state).toBe('never');
    expect(view({ airDate: 'garbage' }).state).toBe('never');
    expect(view({ airDate: at(48), unit: unit({ lastSearch: search() }) }).state).toBe('upcoming');
  });

  it('requested: a pending request, ahead of upcoming and unmonitored, behind a transfer problem', () => {
    const request = { userName: 'Camille', at: at(-30) };
    expect(view({ request }).state).toBe('requested');
    expect(view({ request, monitored: false, airDate: at(24) }).state).toBe('requested');
    expect(view({ request, unit: unit({ transfer: transfer('failed') }) }).state).toBe('failed');
    expect(view({ request }).title.params).toMatchObject({ user: 'Camille', date: `date:${at(-30).slice(0, 10)}` });
    expect(view({ request: {} }).title.params['date']).toBe('');
  });

  it('searching comes from a searching leaf, and wins over every event', () => {
    const v = view({ leaves: [leaf({ state: 'searching' })], unit: unit({ transfer: transfer('failed') }) });
    expect(v).toMatchObject({ state: 'searching', step: 0, stepState: 'active', spin: true });
    expect(v.chip).toMatchObject({ busy: true, percent: null });
  });

  it('found_none: a search without releases, and a busy or timed-out one reads the same', () => {
    expect(view({ unit: unit({ lastSearch: search() }) }).state).toBe('found_none');
    expect(view({ unit: unit({ lastSearch: search({ outcome: 'busy' }) }) }).state).toBe('found_none');
    expect(view({ unit: unit({ lastSearch: search({ outcome: 'timed_out' }) }) }).state).toBe('found_none');
    expect(view({ unit: unit({ lastSearch: search({ outcome: 'busy', found: 9 }) }) }).state).toBe('found_none');
  });

  it('none_matched: releases found, none kept, with the reasons', () => {
    const v = view({ unit: unit({ lastSearch: search({ found: 34, rejections: [{ code: 'LANG', count: 20 }, { code: 'SIZE', count: 9 }] }) }) });
    expect(v.state).toBe('none_matched');
    expect(v.title.params).toMatchObject({ found: 34, reasons: '20 LANG, 9 SIZE', why: ' (20 LANG, 9 SIZE)' });
    expect(view({ unit: unit({ lastSearch: search({ found: 3 }) }) }).title.params['why']).toBe('');
  });

  it('a grabbed search with no leaf is history: it does not read as in flight', () => {
    expect(view({ unit: unit({ lastSearch: search({ outcome: 'grabbed', found: 3, eligible: 1 }) }) }).state).toBe('never');
  });

  it('a grabbed search whose transfer was removed reads its time and next run, not never searched', () => {
    const u = unit({ lastSearch: search({ at: at(-5), outcome: 'grabbed', found: 3, eligible: 1, nextAt: at(2) }), transfer: transfer('removed', 1) });
    const v = view({ unit: u });
    expect(v.state).toBe('never');
    expect([v.title.key, v.detail?.key, v.line?.key, v.short?.key]).toEqual(['acquisition.never.title_searched', 'acquisition.never.detail_searched_next', 'acquisition.never.line_searched_next', 'acquisition.never.short_searched']);
    expect(v.detail?.params).toMatchObject({ when: 'when:-5h', next: 'when:2h' });
    expect(view({ unit: unit({ lastSearch: search({ outcome: 'grabbed' }) }) }).detail?.key).toBe('acquisition.never.detail_searched');
    expect(view({ unit: u, canGrab: false, canManageQueue: false }).title.key).toBe('acquisition.never.title_viewer');
  });

  it('an approved request is no request: the search or the transfer tells where the unit stands', () => {
    expect(view({ request: null, unit: unit({ lastSearch: search() }) }).state).toBe('found_none');
    expect(view({ request: null }).state).toBe('never');
    expect(view({ request: null, unit: unit({ transfer: transfer('failed') }) }).state).toBe('failed');
  });

  it.each<TransferKind>(['grabbed', 'started', 'stalled', 'downloaded', 'retry_import', 'manual_import'])('transfer %s with no leaf is not in flight', (kind) => {
    expect(view({ unit: unit({ transfer: transfer(kind) }) }).state).toBe('never');
  });

  it.each<[TransferKind, AcquisitionState]>([
    ['import_failed', 'import_failed'],
    ['failed', 'failed'],
  ])('transfer %s reads as %s without a leaf', (kind, state) => {
    expect(view({ unit: unit({ transfer: transfer(kind) }) }).state).toBe(state);
  });

  it.each<TransferKind>(['imported', 'removed', 'blocklisted'])('transfer %s is history and says nothing', (kind) => {
    expect(view({ unit: unit({ transfer: transfer(kind) }) }).state).toBe('never');
    expect(view({ unit: unit({ transfer: transfer(kind, 5), lastSearch: search({ at: at(-9) }) }) }).state).toBe('found_none');
  });

  it('reads the newest of the search and the transfer', () => {
    expect(view({ unit: unit({ lastSearch: search({ at: at(-5) }), transfer: transfer('failed', 1) }) }).state).toBe('failed');
    expect(view({ unit: unit({ lastSearch: search({ at: at(-1) }), transfer: transfer('failed', 5) }) }).state).toBe('found_none');
    expect(view({ unit: unit({ lastSearch: search({ at: at(-1), found: 4 }), transfer: transfer('import_failed', 5) }) }).state).toBe('none_matched');
  });

  it('a transfer problem outranks a pending request, an air date and the monitoring flag', () => {
    const u = unit({ transfer: transfer('import_failed') });
    expect(view({ unit: u, request: { userName: 'A' }, airDate: at(10), monitored: false }).state).toBe('import_failed');
  });

  it('a leaf outranks stale events', () => {
    expect(view({ leaves: [leaf()], unit: unit({ transfer: transfer('failed') }) }).state).toBe('downloading');
  });

  it.each<[DownloadLeaf['state'], AcquisitionState]>([
    ['active', 'downloading'],
    ['queued', 'queued'],
    ['paused', 'queued'],
    ['stalled', 'stalled'],
    ['importing', 'importing'],
    ['searching', 'searching'],
  ])('leaf phase %s reads as %s', (phase, state) => {
    expect(view({ leaves: [leaf({ state: phase })] }).state).toBe(state);
  });

  it('folds several leaves of a title: a stalled one outranks an active one', () => {
    expect(view({ leaves: [leaf(), leaf({ state: 'stalled' })] }).state).toBe('stalled');
  });

  it('survives a search with an unparseable date', () => {
    const v = view({ unit: unit({ lastSearch: search({ at: 'garbage', nextAt: 'garbage' }) }) });
    expect(v.state).toBe('found_none');
    expect(v.line?.params['when']).toBe('');
    expect(v.line?.params['next']).toBe('');
  });
});

describe('describeAcquisition: awaiting metadata', () => {
  it('a file-less book never enriched waits, ahead of a request and a missing search', () => {
    expect(view({ awaitingMetadata: true, request: {} }).state).toBe('awaiting_metadata');
    expect(view({ awaitingMetadata: true }).actions).toEqual([]);
  });

  it('a transfer in flight and a file keep their own state', () => {
    expect(view({ awaitingMetadata: true, leaves: [leaf()] }).state).toBe('downloading');
    expect(view({ awaitingMetadata: true, hasFile: true }).state).toBe('available');
  });
});

describe('describeAcquisition: layout', () => {
  const layout: [AcquisitionState, Partial<Parameters<typeof view>[0]>, number, string][] = [
    ['unmonitored', { monitored: false }, 0, 'idle'],
    ['never', {}, 0, 'idle'],
    ['unprofiled', { profiled: false }, 0, 'warn'],
    ['found_none', { unit: unit({ lastSearch: search() }) }, 0, 'warn'],
    ['none_matched', { unit: unit({ lastSearch: search({ found: 2 }) }) }, 0, 'warn'],
    ['requested', { request: {} }, 0, 'idle'],
    ['awaiting_metadata', { awaitingMetadata: true }, 0, 'active'],
    ['queued', { leaves: [leaf({ state: 'queued' })] }, 1, 'active'],
    ['downloading', { leaves: [leaf()] }, 1, 'active'],
    ['stalled', { leaves: [leaf({ state: 'stalled' })] }, 1, 'warn'],
    ['failed', { unit: unit({ transfer: transfer('failed') }) }, 1, 'fail'],
    ['import_failed', { unit: unit({ transfer: transfer('import_failed') }) }, 2, 'fail'],
    ['importing', { leaves: [leaf({ state: 'importing' })] }, 2, 'active'],
  ];

  it.each(layout)('%s sits on its stepper step', (state, over, step, stepState) => {
    const v = view(over);
    expect(v.state).toBe(state);
    expect(v.step).toBe(step);
    expect(v.stepState).toBe(stepState);
    expect(v.showStepper).toBe(true);
    expect(v.compact).toBe(false);
  });

  it('tones: neutral, info, warning, error', () => {
    expect(view({ monitored: false }).tone).toBe('neutral');
    expect(view({ leaves: [leaf()] }).tone).toBe('info');
    expect(view({ unit: unit({ lastSearch: search() }) }).tone).toBe('warning');
    expect(view({ unit: unit({ transfer: transfer('failed') }) }).tone).toBe('error');
    expect(needsAttention(view({ unit: unit({ transfer: transfer('failed') }) }))).toBe(true);
    expect(needsAttention(view({ leaves: [leaf()] }))).toBe(false);
  });

  it('worthSummary: in flight or failing, not merely waiting, not compact', () => {
    expect(worthSummary(view({ leaves: [leaf()] }))).toBe(true);
    expect(worthSummary(view({ unit: unit({ lastSearch: search() }) }))).toBe(true);
    for (const o of [{}, { monitored: false }, { airDate: at(9) }, { request: {} }, { hasFile: true }, { hasFile: true, leaves: [leaf()] }]) {
      expect(worthSummary(view(o))).toBe(false);
    }
  });
});

describe('describeAcquisition: facts of a transfer', () => {
  it('gives the percent, the speed and the time left', () => {
    const v = view({ leaves: [leaf({ percent: 50, dlspeed: 100, eta: 360 })] });
    expect(v.percent).toBe(50);
    expect(v.title.params).toMatchObject({
      percent: '50%',
      pct: ' · 50%',
      facts: '100B/s · 360s left',
      eta: '360s',
      left: ' · 360s left',
    });
    expect(v.chip).toMatchObject({ percent: 50, busy: false });
  });

  it('leaves out what is unknown', () => {
    const v = view({ leaves: [leaf({ percent: 50 })] });
    expect(v.title.params).toMatchObject({ facts: '', eta: '', left: '' });
  });

  it('leaves out the detail a title already says', () => {
    for (const state of ['queued', 'searching', 'importing'] as const) expect(view({ leaves: [leaf({ state })] }).detail).toBeNull();
    const failed = { unit: unit({ transfer: transfer('import_failed') }) };
    expect(view(failed).detail).toBeNull();
    expect(view({ ...failed, canGrab: false, canManageQueue: false }).detail?.key).toBe('acquisition.import_failed.detail_viewer');
  });

  it('ignores an absurd ETA', () => {
    expect(view({ leaves: [leaf({ eta: 8640000 })] }).title.params['eta']).toBe('');
  });

  it('has no percent without a leaf, or for a finished one', () => {
    expect(view({ unit: unit({ transfer: transfer('failed') }) }).title.params['pct']).toBe('');
    expect(view({ leaves: [leaf({ percent: 100 })] }).percent).toBeNull();
  });

  it('sums the speeds of several leaves', () => {
    const v = view({ leaves: [leaf({ dlspeed: 5 }), leaf({ dlspeed: 7 })] });
    expect(v.title.params['facts']).toBe('12B/s');
  });
});

describe('describeAcquisition: next search and counts', () => {
  const none = (o: Partial<LastSearch>) => ({ unit: unit({ lastSearch: search(o) }) });

  it('uses the _next wording only for a future next search, for an admin', () => {
    const next = view(none({ nextAt: at(4) }));
    expect(next.detail?.key).toBe('acquisition.found_none.detail_next');
    expect(next.line?.key).toBe('acquisition.found_none.line_next');
    expect(next.line?.params['next']).toBe('when:4h');
    expect(view(none({ nextAt: at(-1) })).line?.key).toBe('acquisition.found_none.line');
    expect(view(none({})).detail?.key).toBe('acquisition.found_none.detail');
    expect(view({ ...none({ nextAt: at(4) }), canGrab: false, canManageQueue: false }).line?.key).toBe('acquisition.found_none.line_viewer');
  });

  it('a failed transfer reads the schedule of the unit newest search', () => {
    const failed = view({ unit: unit({ transfer: transfer('failed'), lastSearch: search({ at: at(-9), nextAt: at(2) }) }) });
    expect(failed.state).toBe('failed');
    expect(failed.detail?.key).toBe('acquisition.failed.detail_next');
    expect(failed.line?.key).toBe('acquisition.failed.line_next');
    expect(failed.line?.params['next']).toBe('when:2h');
    expect(view({ unit: unit({ transfer: transfer('failed') }) }).line?.key).toBe('acquisition.failed.line');
    expect(view({ unit: unit({ transfer: transfer('failed'), lastSearch: search({ at: at(-9), nextAt: at(-2) }) }) }).line?.key).toBe('acquisition.failed.line');
  });

  it('none_matched: the title and the line carry the count, the detail drops the reasons when there are none', () => {
    const v = view(none({ found: 7, rejections: [{ code: 'LANG', count: 7 }], nextAt: at(5) }));
    expect(v.title).toMatchObject({ key: 'acquisition.none_matched.title', count: 7 });
    expect(v.line).toMatchObject({ key: 'acquisition.none_matched.line_next', count: 7 });
    expect(v.detail).toMatchObject({ key: 'acquisition.none_matched.detail', count: null });
    expect(view(none({ found: 7 })).detail?.key).toBe('acquisition.none_matched.detail_noreasons');
    expect(view(none({ found: 7, nextAt: at(5) })).detail?.key).toBe('acquisition.none_matched.detail_noreasons');
  });

  it('none_matched for a viewer has no count', () => {
    const v = view({ ...none({ found: 7 }), canGrab: false, canManageQueue: false });
    expect(v.title).toMatchObject({ key: 'acquisition.none_matched.title_viewer', count: null });
    expect(v.line?.count).toBeNull();
  });
});

describe('describeAcquisition: wording variants', () => {
  it('admin keys carry no suffix, viewer keys end with _viewer', () => {
    const a = view({ leaves: [leaf()] });
    const v = view({ leaves: [leaf()], canGrab: false, canManageQueue: false });
    expect(a.title.key).toBe('acquisition.downloading.title');
    expect(v.title.key).toBe('acquisition.downloading.title_viewer');
  });

  it('a viewer without an ETA reads the _soon texts, with one the plain ones', () => {
    const soon = view({ leaves: [leaf()], canGrab: false, canManageQueue: false });
    expect([soon.detail?.key, soon.line?.key, soon.short?.key]).toEqual([
      'acquisition.downloading.detail_soon_viewer',
      'acquisition.downloading.line_soon_viewer',
      'acquisition.downloading.short_soon_viewer',
    ]);
    const eta = view({ leaves: [leaf({ eta: 600 })], canGrab: false, canManageQueue: false });
    expect([eta.detail?.key, eta.line?.key, eta.short?.key]).toEqual([
      'acquisition.downloading.detail_viewer',
      'acquisition.downloading.line_viewer',
      'acquisition.downloading.short_viewer',
    ]);
    expect(view({ leaves: [leaf()] }).detail?.key).toBe('acquisition.downloading.detail');
    expect(soon.title.key).toBe('acquisition.downloading.title_viewer');
  });

  it('a request without a user or a date has its own wording', () => {
    expect(view({ request: {} }).title.key).toBe('acquisition.requested.title_nouser');
    expect(view({ request: { userName: 'A' } }).title.key).toBe('acquisition.requested.title');
    expect(view({ request: {} }).detail?.key).toBe('acquisition.requested.detail_nodate');
    expect(view({ request: { at: at(-1) } }).detail?.key).toBe('acquisition.requested.detail');
    expect(view({ request: {}, canGrab: false, canManageQueue: false }).detail?.key).toBe('acquisition.requested.detail_nodate_viewer');
    expect(view({ request: { at: at(-1) }, canGrab: false, canManageQueue: false }).title.key).toBe('acquisition.requested.title_viewer');
    expect(view({ request: {}, canApprove: true }).actions.map((x) => [x.id, x.lead])).toEqual([['approve', true]]);
    expect(view({ request: {}, canApprove: true, canGrab: false, canManageQueue: false }).actions.map((x) => x.id)).toEqual(['approve']);
    expect(view({ request: {}, canGrab: false, canManageQueue: false }).actions).toEqual([]);
  });
});

describe('describeAcquisition: scopes', () => {
  const ep = { scope: 'episode' as const, episodeNumber: 3, seasonNumber: 2 };

  it('an episode reads its own leaf and ignores another episode', () => {
    expect(view({ ...ep, leaves: [leaf({ episodeNumber: 3 })] }).state).toBe('downloading');
    expect(view({ ...ep, leaves: [leaf({ episodeNumber: 4 })] }).state).toBe('never');
  });

  it('an episode inside its season pack says so, with the pack wording and actions', () => {
    const v = view({ ...ep, seasonEpisodeCount: 8, leaves: [leaf()] });
    expect(v).toMatchObject({ state: 'downloading', viaPack: true });
    expect(v.title.key).toBe('acquisition.pack.title');
    expect(v.title.params['season']).toBe(2);
    expect(ids(v)).toEqual(['view_season', 'details', 'cancel_pack']);
    expect(v.actions.find((a) => a.id === 'cancel_pack')?.params).toEqual({ count: 8 });
    expect(v.actions.every((a) => !a.lead)).toBe(true);
  });

  it('prefers the episode own download to the pack', () => {
    const v = view({ ...ep, leaves: [leaf({ percent: 80, episodeNumber: 3 }), leaf({ percent: 10 })] });
    expect(v).toMatchObject({ viaPack: false, percent: 80 });
    expect(v.title.key).toBe('acquisition.downloading.title');
    expect(ids(v)).toEqual(['details', 'search', 'manual_search', 'cancel']);
    expect(v.actions.map((a) => a.transfer?.queueId)).toEqual([5, 5, 5, 5]);
  });

  it('offers the replacing searches only to who may both grab and manage the queue', () => {
    const own = { ...ep, leaves: [leaf({ episodeNumber: 3 })] };
    expect(ids(view({ ...own, canManageQueue: false }))).toEqual(['details']);
    expect(ids(view({ scope: 'season', seasonNumber: 2, seasonEpisodeCount: 8, leaves: [leaf()] }))).toEqual(['details', 'search', 'manual_search', 'cancel_pack']);
  });

  it('an episode reads its season unit when its own says nothing', () => {
    const v = view({ ...ep, unit: unit(), parent: unit({ lastSearch: search() }) });
    expect(v).toMatchObject({ state: 'found_none', viaPack: true });
  });

  it('an episode takes the newest of its own and its season facts', () => {
    expect(view({ ...ep, unit: unit({ lastSearch: search({ at: at(-8) }) }), parent: unit({ transfer: transfer('failed', 1) }) }).state).toBe('failed');
    expect(view({ ...ep, unit: unit({ lastSearch: search({ at: at(-1) }) }), parent: unit({ transfer: transfer('failed', 8) }) }).state).toBe('found_none');
    expect(view({ ...ep, unit: unit({ lastSearch: search({ at: at(-1) }) }), parent: unit({ transfer: transfer('failed', 8) }) }).viaPack).toBe(false);
  });

  it('an item reads its parent unit like an episode reads its season', () => {
    const track = { scope: 'item' as const, itemId: 7 };
    expect(view({ ...track, unit: unit(), parent: unit({ lastSearch: search() }) })).toMatchObject({ state: 'found_none', viaPack: true });
    expect(view({ ...track, unit: unit({ lastSearch: search({ at: at(-1) }) }), parent: unit({ transfer: transfer('failed', 8) }) }).state).toBe('found_none');
    expect(view({ ...track, unit: unit(), parent: unit({ transfer: transfer('failed', 1) }) }).state).toBe('failed');
  });

  it('a season reads only the season unit, not its episodes', () => {
    const v = view({ scope: 'season', seasonNumber: 2, unit: unit(), parent: unit({ lastSearch: search() }) });
    expect(v.state).toBe('never');
  });

  it('a season reads its pack leaf with the banner wording, and no episode leaf', () => {
    const v = view({ scope: 'season', seasonNumber: 2, leaves: [leaf()] });
    expect(v.title.key).toBe('acquisition.season_pack.title');
    expect(v.detail?.key).toBe('acquisition.season_pack.detail');
    expect(v.line?.key).toBe('acquisition.season_pack.line');
    expect(v.short?.key).toBe('acquisition.season_pack.short');
    expect(ids(view({ scope: 'season', leaves: [leaf()] }))).toEqual(['details', 'search', 'manual_search', 'cancel_pack']);
    expect(view({ scope: 'season', leaves: [leaf({ episodeNumber: 3 })] }).state).toBe('never');
  });

  it('a viewer of a season pack without an ETA reads the soon wording', () => {
    const v = view({ scope: 'season', canGrab: false, canManageQueue: false, leaves: [leaf()] });
    expect(v.detail?.key).toBe('acquisition.season_pack.detail_soon_viewer');
    expect(v.line?.key).toBe('acquisition.season_pack.line_soon_viewer');
  });

  it('an item reads the leaves that name it, or name no item', () => {
    const item = { scope: 'item' as const, itemId: 7 };
    expect(view({ ...item, leaves: [leaf({ itemIds: [7] })] }).state).toBe('downloading');
    expect(view({ ...item, leaves: [leaf({ itemIds: [8] })] }).state).toBe('never');
    expect(view({ ...item, leaves: [leaf()] }).state).toBe('downloading');
  });

  it('a title and a want read every leaf', () => {
    expect(view({ scope: 'title', leaves: [leaf({ episodeNumber: 5 })] }).state).toBe('downloading');
    expect(view({ scope: 'want', leaves: [leaf()] }).state).toBe('downloading');
  });
});

describe('describeAcquisition: actions', () => {
  const none = (o: Partial<LastSearch> = {}) => ({ unit: unit({ lastSearch: search(o) }) });

  it('admin, unmonitored and never searched', () => {
    expect(view({ monitored: false }).actions).toMatchObject([{ id: 'monitor', lead: true }, { id: 'manual_search', lead: false }]);
    expect(view().actions).toMatchObject([
      { id: 'search', lead: true, labelKey: 'acquisition.action.search_now' },
      { id: 'manual_search', lead: false },
    ]);
  });

  it('admin, nothing found: the title can edit its profile, a unit cannot', () => {
    expect(ids(view(none()))).toEqual(['search', 'manual_search']);
    expect(view(none()).actions[0].labelKey).toBe('acquisition.action.search_again');
    for (const scope of ['season', 'item'] as AcquisitionScope[]) expect(ids(view({ ...none(), scope }))).toEqual(['search', 'manual_search']);
    const episode = view({ ...none(), scope: 'episode' });
    expect(ids(episode)).toEqual(['search', 'manual_search']);
    expect(episode.actions[0].labelKey).toBe('acquisition.action.search_episode');
  });

  it('each action needs its own permission', () => {
    const imp = { unit: unit({ transfer: transfer('import_failed') }) };
    expect(ids(view({ ...imp, canManageQueue: false }))).toEqual(['details']);
    expect(ids(view({ ...imp, canGrab: false }))).toEqual(['retry_import', 'manual_import', 'change_release']);
    expect(ids(view({ leaves: [leaf()], canManageQueue: false }))).toEqual(['details']);
    expect(ids(view({ unit: unit({ transfer: transfer('failed') }), canGrab: false }))).toEqual([]);
  });

  it('no quality profile: never searched, whatever the history, until one is chosen', () => {
    const v = view({ profiled: false, unit: unit({ lastSearch: search() }) });
    expect(v).toMatchObject({ state: 'unprofiled', tone: 'warning' });
    expect(v.actions).toMatchObject([{ id: 'edit_profile', lead: true, labelKey: 'acquisition.action.choose_profile' }]);
    expect(ids(view({ profiled: false, canEditProfile: false }))).toEqual([]);
    expect(ids(view({ profiled: false, scope: 'episode' }))).toEqual([]);
    expect(view({ profiled: false, leaves: [leaf()] }).state).toBe('downloading');
    expect(view({ profiled: false, monitored: false }).state).toBe('unmonitored');
    expect(view({ profiled: undefined }).state).toBe('never');
  });

  it('a kind without a profile editor never offers edit_profile', () => {
    expect(ids(view({ ...none({ found: 34 }), editableProfile: false }))).not.toContain('edit_profile');
  });

  it('admin, none matched: the releases with their count', () => {
    const v = view(none({ found: 34 }));
    expect(v.actions[0]).toMatchObject({ id: 'view_releases', lead: true, params: { count: 34 } });
    expect(ids(v)).toEqual(['view_releases', 'edit_profile']);
    expect(ids(view({ ...none({ found: 34 }), scope: 'episode' }))).toEqual(['view_releases']);
  });

  it('admin, in flight: no lead, details, the replacing searches and cancel', () => {
    for (const state of ['active', 'queued'] as const) {
      const v = view({ leaves: [leaf({ state })] });
      expect(ids(v)).toEqual(['details', 'search', 'manual_search', 'cancel']);
      expect(v.actions.some((a) => a.lead)).toBe(false);
    }
  });

  it('admin, no queue row yet: queued, with nothing that needs a transfer whatever the last one was', () => {
    const pending = leaf({ state: 'queued', queueId: null });
    const u = unit({ transfer: transfer('removed') });
    expect(view({ scope: 'season', leaves: [pending], unit: u })).toMatchObject({ state: 'queued', actions: [], transfer: null });
    expect(ids(view({ scope: 'episode', episodeNumber: 3, leaves: [pending] }))).toEqual(['view_season']);
  });

  it('acts on the transfer in flight, not on the last one the title was loaded with', () => {
    const v = view({ leaves: [leaf({ state: 'queued', queueId: 9 })], unit: unit({ transfer: transfer('removed') }) });
    expect(v.actions.map((a) => a.transfer?.queueId)).toEqual([9, 9, 9, 9]);
  });

  it('acts on the download whose state shows, the newest of several', () => {
    const leaves = [leaf({ queueId: 1 }), leaf({ state: 'stalled', queueId: 2 }), leaf({ state: 'stalled', queueId: 3 }), leaf({ queueId: 4 })];
    expect(view({ leaves })).toMatchObject({ state: 'stalled', transfer: { queueId: 3 } });
  });

  it('a server that names no queue row: the newest transfer of the unit or its season stands in', () => {
    const old = leaf({ queueId: undefined });
    expect(view({ leaves: [old], unit: unit({ transfer: transfer('grabbed') }) }).transfer).toEqual({ queueId: 1, want: null });
    const parent = unit({ transfer: { ...transfer('grabbed', 1), queueId: 8 } });
    expect(view({ scope: 'episode', episodeNumber: 3, leaves: [old], unit: unit({ transfer: transfer('failed', 5) }), parent }).transfer?.queueId).toBe(8);
    expect(view({ leaves: [old] }).actions).toEqual([]);
  });

  it('a book want reads its own downloads and carries its want to the action', () => {
    const w = (family: string): UnitAcquisition => ({ ...unit(), family, language: null }) as UnitAcquisition;
    const leaves = [leaf({ queueId: 7, want: { family: 'audio', language: null } })];
    expect(view({ scope: 'want', unit: w('audio'), leaves }).actions[0].transfer).toEqual({ queueId: 7, want: { family: 'audio', language: null } });
    expect(view({ scope: 'want', unit: w('text'), leaves }).state).toBe('never');
  });

  it('admin, stalled, failed, import failed', () => {
    expect(ids(view({ leaves: [leaf({ state: 'stalled' })] }))).toEqual(['change_release', 'details']);
    const failed = view({ unit: unit({ transfer: transfer('failed') }) });
    expect(ids(failed)).toEqual(['search', 'import_detail', 'manual_search', 'history']);
    expect(failed.actions.map((a) => a.transfer?.queueId)).toEqual([undefined, 1, undefined, undefined]);
    expect(failed.actions[0]).toMatchObject({ lead: true, labelKey: 'acquisition.action.search_other' });
    const imp = view({ unit: unit({ transfer: transfer('import_failed') }) });
    expect(ids(imp)).toEqual(['retry_import', 'import_detail', 'manual_import', 'change_release']);
    expect(imp.actions[0].lead).toBe(true);
    expect(imp.actions[3].labelKey).toBe('acquisition.action.blocklist');
  });

  it('admin, nothing to press while searching, importing, requested or upcoming', () => {
    expect(view({ leaves: [leaf({ state: 'searching' })] }).actions).toEqual([]);
    expect(view({ leaves: [leaf({ state: 'importing' })] }).actions).toEqual([]);
    expect(view({ request: {} }).actions).toEqual([]);
    expect(view({ airDate: at(5) }).actions).toEqual([]);
  });

  it('at most one lead action, and it comes first', () => {
    for (const v of [view(), view(none()), view(none({ found: 2 })), view({ unit: unit({ transfer: transfer('failed') }) }), view({ monitored: false })]) {
      expect(v.actions.filter((a) => a.lead)).toHaveLength(1);
      expect(v.actions[0].lead).toBe(true);
    }
  });

  it('viewer: request an unmonitored title that can be requested', () => {
    expect(view({ canGrab: false, canManageQueue: false, monitored: false, canRequest: true }).actions).toMatchObject([{ id: 'request', lead: true }]);
    expect(view({ canGrab: false, canManageQueue: false, monitored: false }).actions).toEqual([]);
  });

  it('viewer: be notified when nothing is coming, unless already watching', () => {
    const states = [
      {},
      none(),
      none({ found: 3 }),
      { unit: unit({ transfer: transfer('failed') }) },
      { unit: unit({ transfer: transfer('import_failed') }) },
    ];
    for (const s of states) {
      expect(view({ ...s, canGrab: false, canManageQueue: false }).actions).toMatchObject([{ id: 'notify', lead: true }]);
      expect(view({ ...s, canGrab: false, canManageQueue: false, watching: true }).actions).toEqual([]);
    }
  });

  it('viewer: nothing while in flight, requested or upcoming', () => {
    for (const s of [{ leaves: [leaf()] }, { leaves: [leaf({ state: 'stalled' })] }, { leaves: [leaf({ state: 'queued' })] }, { leaves: [leaf({ state: 'importing' })] }, { leaves: [leaf({ state: 'searching' })] }, { request: {} }, { airDate: at(4) }]) {
      expect(view({ ...s, canGrab: false, canManageQueue: false }).actions).toEqual([]);
    }
  });

  it('no action at all when the view is not interactive', () => {
    const scenarios: Partial<AcquisitionInput>[] = [{ monitored: false, canRequest: true }, {}, none(), none({ found: 2 }), { leaves: [leaf()] }, { leaves: [leaf({ state: 'stalled' })] }, { unit: unit({ transfer: transfer('failed') }) }, { unit: unit({ transfer: transfer('import_failed') }) }];
    for (const s of scenarios) {
      for (const admin of [true, false]) {
        expect(view({ ...s, canGrab: admin, canManageQueue: admin, interactive: false }).actions).toEqual([]);
      }
    }
    expect(view({ interactive: false }).actions).toEqual([]);
    expect(view({ interactive: true }).actions.length).toBeGreaterThan(0);
  });

  it('a unit with its file and an upgrade in flight has no action', () => {
    expect(view({ hasFile: true, leaves: [leaf()] }).actions).toEqual([]);
  });
});

describe('describeAcquisition: every emitted text and icon exists', () => {
  const searches: (LastSearch | null)[] = [
    null,
    search(),
    search({ nextAt: at(3) }),
    search({ outcome: 'busy' }),
    search({ outcome: 'timed_out', found: 2 }),
    search({ found: 5 }),
    search({ found: 5, nextAt: at(3), rejections: [{ code: 'LANG', count: 5 }] }),
    search({ found: 1, rejections: [{ code: 'LANG', count: 1 }] }),
    search({ outcome: 'grabbed', found: 2, eligible: 1 }),
  ];
  const transfers: (Transfer | null)[] = [null, ...(['grabbed', 'started', 'stalled', 'downloaded', 'import_failed', 'imported', 'failed', 'removed', 'retry_import', 'manual_import', 'blocklisted'] as TransferKind[]).map((k) => transfer(k, 2))];
  const leafSets: DownloadLeaf[][] = [
    [],
    ...(['active', 'queued', 'paused', 'stalled', 'importing', 'searching'] as const).flatMap((state) => [
      [leaf({ state })],
      [leaf({ state, episodeNumber: 3 })],
      [leaf({ state, percent: 20, size: 1000, dlspeed: 10, eta: 90, episodeNumber: 3 })],
    ]),
  ];
  const requests = [null, {}, { userName: 'A', at: at(-5) }];
  const scopes: AcquisitionScope[] = ['title', 'season', 'episode', 'item', 'want'];

  it('walks every state, scope and role', { timeout: 30_000 }, () => {
    const seen = new Set<AcquisitionState>();
    const families = new Set<string>();
    const missing: string[] = [];
    let count = 0;
    for (const scope of scopes) {
      for (const admin of [true, false]) {
        for (const ls of searches) {
          for (const tr of transfers) {
            for (const leaves of leafSets) {
              for (const request of requests) {
                for (const extra of [{}, { monitored: false }, { airDate: at(30) }, { hasFile: true }, { watching: true, canRequest: true }, { awaitingMetadata: true }]) {
                  const v = view({
                    scope,
                    canGrab: admin,
                    canManageQueue: admin,
                    episodeNumber: 3,
                    seasonNumber: 2,
                    itemId: 7,
                    seasonEpisodeCount: 8,
                    unit: unit({ lastSearch: ls, transfer: tr }),
                    parent: unit({ lastSearch: ls, transfer: tr }),
                    leaves,
                    request,
                    ...extra,
                  });
                  count++;
                  seen.add(v.state);
                  if (v.state === 'available') continue;
                  const texts = [v.title, v.detail, v.line, v.short].filter((t): t is AcquisitionText => t !== null);
                  for (const t of texts) {
                    families.add(t.key.split('.')[1]);
                    if (!textExists(t)) missing.push(t.key);
                  }
                  if (!v.title || !v.line || !v.short) missing.push(`empty part of ${v.state}`);
                  if (!(v.icon in icons)) missing.push(`icon ${v.icon}`);
                  for (const a of v.actions) {
                    const n = a.params?.['count'];
                    const ok = typeof n === 'number' ? flat.has(`${a.labelKey}_one`) && flat.has(`${a.labelKey}_other`) : flat.has(a.labelKey);
                    if (!ok) missing.push(a.labelKey);
                    if (!(a.icon in icons)) missing.push(`icon ${a.icon}`);
                  }
                }
              }
            }
          }
        }
      }
    }
    expect(count).toBeGreaterThan(1000);
    expect([...new Set(missing)]).toEqual([]);
    expect([...seen].sort()).toEqual(
      ['available', 'awaiting_metadata', 'downloading', 'failed', 'found_none', 'import_failed', 'importing', 'never', 'none_matched', 'queued', 'requested', 'searching', 'stalled', 'unmonitored', 'upcoming'].sort(),
    );
    expect([...families].sort()).toEqual(
      ['awaiting_metadata', 'downloading', 'failed', 'found_none', 'import_failed', 'importing', 'never', 'none_matched', 'pack', 'queued', 'requested', 'searching', 'season_pack', 'stalled', 'unmonitored', 'upcoming'].sort(),
    );
  });

  it('has the stepper names and the time-left text', () => {
    for (const k of ['acquisition.step.search', 'acquisition.step.download', 'acquisition.step.import', 'acquisition.left']) expect(flat.has(k)).toBe(true);
  });
});

describe('acquisitionGlyph', () => {
  it('draws nothing for a unit that has its file or is not wanted', () => {
    expect(acquisitionGlyph(view({ hasFile: true }))).toBeNull();
    expect(acquisitionGlyph(view({ monitored: false }))).toBeNull();
  });

  it('is a ring with the percent while downloading, a spinner while searching or at 0 %', () => {
    expect(acquisitionGlyph(view({ leaves: [leaf({ percent: 40 })] }))).toMatchObject({ kind: 'progress', percent: 40 });
    expect(acquisitionGlyph(view({ leaves: [leaf({ percent: 0 })] }))).toMatchObject({ kind: 'spinner', percent: null });
    expect(acquisitionGlyph(view({ leaves: [leaf({ state: 'searching' })] }))).toMatchObject({ kind: 'spinner', percent: null });
  });

  it('is the icon and tone of the state otherwise', () => {
    expect(acquisitionGlyph(view({ unit: unit({ lastSearch: search() }) }))).toMatchObject({ kind: 'icon', icon: 'SearchX', tone: 'warning' });
    expect(acquisitionGlyph(view({ unit: unit({ transfer: transfer('failed') }) }))).toMatchObject({ kind: 'icon', tone: 'error' });
    expect(acquisitionGlyph(view({}))).toMatchObject({ kind: 'icon', icon: 'Clock' });
  });
});
