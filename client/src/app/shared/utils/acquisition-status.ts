import type { DownloadWant, LastSearch, Transfer, UnitAcquisition, WantAcquisition } from '../../core/services/api/acquisition.model';
import type { DownloadLeaf } from '../../core/services/download-progress.service';
import type { ProgressPhase } from '../../core/enums/download-progress-state.enum';
import { foldLeaves, qbStateBadgeClass, qbStateLabelKey } from './download-format';

/** What the status describes: the title (movie, album, comic, book), a season, an episode, a track or issue, a book want. */
export type AcquisitionScope = 'title' | 'season' | 'episode' | 'item' | 'want';

export type AcquisitionState =
  | 'available'
  | 'unmonitored'
  | 'upcoming'
  | 'never'
  | 'unprofiled'
  | 'searching'
  | 'found_none'
  | 'none_matched'
  | 'requested'
  | 'awaiting_metadata'
  | 'queued'
  | 'downloading'
  | 'paused'
  | 'stalled'
  | 'failed'
  | 'import_failed'
  | 'importing';

export type AcquisitionTone = 'neutral' | 'info' | 'warning' | 'error' | 'success';

/** What a button of the status does; the host maps each to a call. */
export type AcquisitionActionId =
  | 'monitor'
  | 'search'
  | 'manual_search'
  | 'view_releases'
  | 'edit_profile'
  | 'request'
  | 'notify'
  | 'approve'
  | 'details'
  | 'import_detail'
  | 'cancel'
  | 'cancel_pack'
  | 'view_season'
  | 'change_release'
  | 'history'
  | 'retry_import'
  | 'manual_import';

/** The queue row a state stands on, and the book want it serves. */
export interface TransferTarget {
  queueId: number;
  want: DownloadWant | null;
}

export interface AcquisitionAction {
  id: AcquisitionActionId;
  /** The state's own action: outlined and first; the others are ghost. */
  lead: boolean;
  labelKey: string;
  /** Key of the `icons` registry. */
  icon: string;
  params?: Record<string, unknown>;
  /** The transfer it acts on; the grab of a search is made in its place. */
  transfer?: TransferTarget;
}

export interface AcquisitionText {
  key: string;
  params: Record<string, unknown>;
  /** Set when the key has `_one` / `_other` forms chosen by this count. */
  count: number | null;
}

export interface AcquisitionChip {
  labelKey: string;
  params: Record<string, unknown> | null;
  percent: number | null;
  badgeClass: string;
  busy: boolean;
}

export interface AcquisitionView {
  state: AcquisitionState;
  tone: AcquisitionTone;
  /** Key of the `icons` registry. */
  icon: string;
  spin: boolean;
  /** The whole state on one line. */
  line: AcquisitionText | null;
  /** The state in a few words, for cards. */
  short: AcquisitionText | null;
  actions: AcquisitionAction[];
  /** The transfer the state stands on: in flight or failed, null when none. */
  transfer: TransferTarget | null;
  /** Percent of the transfer in flight, null when none or unknown. */
  percent: number | null;
  /** The bar of the work in flight: its percent, `busy` while it has none to tell; null when nothing is in flight. */
  bar: number | 'busy' | null;
  /** The search, or its outcome, stands in for a release this unit had and dropped. */
  replacing: boolean;
  /** Comes with the season it belongs to (an episode inside a pack). */
  viaPack: boolean;
  /** A file exists and a transfer is in flight: only the chip shows. */
  compact: boolean;
  chip: AcquisitionChip | null;
}

export interface AcquisitionFormat {
  /** Relative time ("3 hours ago", "in 2 hours"). */
  when(iso: string): string;
  /** Short calendar date. */
  date(iso: string): string;
  /** A percent (0-100) in the UI language ("45 %"). */
  percent(n: number): string;
  bytes(n: number): string;
  speed(bytesPerSec: number): string;
  /** A duration in seconds ("6 min"). */
  duration(seconds: number): string;
  /** "6 min left". */
  left(seconds: number): string;
  /** "20 wrong language, 9 too large". */
  reasons(rejections: LastSearch['rejections']): string;
}

export interface AcquisitionInput {
  scope: AcquisitionScope;
  /** Holds `media.grab`: release names, reasons, searches, releases, history. */
  canGrab: boolean;
  /** Holds `queue.manage`: cancel, change release, retry and manual import. */
  canManageQueue: boolean;
  /** Holds the permission the monitor toggle needs (the menu's `isAdmin`). */
  canMonitor: boolean;
  /** Holds `media.edit`: the profiles editor. */
  canEditProfile: boolean;
  /** False on a TV: no action at all. */
  interactive?: boolean;
  hasFile: boolean;
  monitored: boolean;
  unit: UnitAcquisition | null | undefined;
  /** The unit a part reads too: an episode its season, a track or issue its title. */
  parent?: UnitAcquisition | null;
  /** In-flight leaves in scope; for an episode its own and its season's pack, for a season its pack and episodes. */
  leaves: readonly DownloadLeaf[];
  /** The episode a `leaves` entry belongs to is this one (episode scope), or the item (item scope). */
  episodeNumber?: number;
  itemId?: number;
  seasonNumber?: number;
  /** False for a season with every aired, monitored episode on disk. */
  incomplete?: boolean;
  /** Episodes the season pack covers. */
  seasonEpisodeCount?: number;
  airDate?: string | null;
  /** A pending request of the viewer for this title. */
  request?: { userName?: string | null; at?: string | null } | null;
  /** A book with no file whose metadata was never fetched: nothing is searched before the first pass. */
  awaitingMetadata?: boolean;
  /** The viewer already asked to be told. */
  watching?: boolean;
  /** False where the kind has no wants or profile editor to open (comics). */
  editableProfile?: boolean;
  /** False when no want carries a quality profile: the sweep never searches it. Unknown reads as profiled. */
  profiled?: boolean;
  /** Whether the title can be requested (viewer without `media.create`). */
  canRequest?: boolean;
  /** The viewer holds `requests.manage` and the title has a pending request to approve. */
  canApprove?: boolean;
  now?: number;
}

/** Transfer events that stay true without a progress leaf; a transfer in flight is told by the progress alone. */
const TRANSFER_STATE: Partial<Record<Transfer['kind'], AcquisitionState>> = {
  import_failed: 'import_failed',
  failed: 'failed',
};

const PHASE_STATE: Record<ProgressPhase, AcquisitionState> = {
  searching: 'searching',
  queued: 'queued',
  active: 'downloading',
  paused: 'paused',
  stalled: 'stalled',
  importing: 'importing',
};

const LAYOUT: Record<AcquisitionState, { tone: AcquisitionTone; icon: string; spin?: boolean }> = {
  available: { tone: 'success', icon: 'CircleCheck' },
  unmonitored: { tone: 'neutral', icon: 'BookmarkOff' },
  upcoming: { tone: 'neutral', icon: 'Calendar' },
  never: { tone: 'neutral', icon: 'Clock' },
  unprofiled: { tone: 'warning', icon: 'Gem' },
  searching: { tone: 'info', icon: 'LoaderCircle', spin: true },
  found_none: { tone: 'warning', icon: 'SearchX' },
  none_matched: { tone: 'warning', icon: 'Filter' },
  requested: { tone: 'info', icon: 'Hourglass' },
  awaiting_metadata: { tone: 'info', icon: 'LoaderCircle', spin: true },
  queued: { tone: 'info', icon: 'Download' },
  downloading: { tone: 'info', icon: 'Download' },
  paused: { tone: 'neutral', icon: 'Pause' },
  stalled: { tone: 'warning', icon: 'TriangleAlert' },
  failed: { tone: 'error', icon: 'CircleX' },
  import_failed: { tone: 'error', icon: 'FileX' },
  importing: { tone: 'info', icon: 'Package' },
};

/** Text colour of each tone, as literal classes so Tailwind finds them. */
export const TONE_TEXT: Record<AcquisitionTone, string> = {
  neutral: 'text-base-content/70',
  info: 'text-info',
  warning: 'text-warning',
  error: 'text-error',
  success: 'text-success',
};

/** Bar colour of each tone, as literal classes so Tailwind finds them. */
export const TONE_PROGRESS: Record<AcquisitionTone, string> = {
  neutral: 'text-base-content/70',
  info: 'progress-info',
  warning: 'progress-warning',
  error: 'progress-error',
  success: 'progress-success',
};

/** The view of a unit with nothing to say; also what an older server's unit reads. */
export const HIDDEN_ACQUISITION_VIEW: AcquisitionView = {
  state: 'available',
  ...LAYOUT.available,
  spin: false,
  line: null,
  short: null,
  actions: [],
  transfer: null,
  percent: null,
  bar: null,
  replacing: false,
  viaPack: false,
  compact: false,
  chip: null,
};

function time(iso: string | null | undefined): number {
  const t = iso ? Date.parse(iso) : NaN;
  return Number.isNaN(t) ? -Infinity : t;
}

/** The book want a unit stands for, null for any other unit. */
export function unitWant(unit: UnitAcquisition | null | undefined): DownloadWant | null {
  if (!unit || !('family' in unit)) return null;
  const { family, language } = unit as WantAcquisition;
  return { family, language };
}

/** The leaves that belong to this unit: an episode's own and its season's pack, a season's pack, an item's own. */
function inScope(i: AcquisitionInput): { own: DownloadLeaf[]; pack: DownloadLeaf[] } {
  if (i.scope === 'episode') {
    const pack = i.leaves.filter((l) => l.episodeNumber == null);
    const own = i.leaves.filter((l) => l.episodeNumber != null && l.episodeNumber === i.episodeNumber);
    return { own, pack };
  }
  if (i.scope === 'season') return { own: i.leaves.filter((l) => l.episodeNumber == null), pack: [] };
  if (i.scope === 'item') {
    const mine = i.leaves.filter((l) => l.itemIds?.includes(i.itemId ?? -1) || !l.itemIds?.length);
    return { own: mine, pack: [] };
  }
  const want = i.scope === 'want' ? unitWant(i.unit) : null;
  return { own: i.leaves.filter((l) => !want || !l.want || (l.want.family === want.family && l.want.language === want.language)), pack: [] };
}

/** The transfer behind the state the leaves fold into; null for a search and for a grab with no queue row yet. */
function transferOf(leaves: DownloadLeaf[], state: DownloadLeaf['state'] | '', i: AcquisitionInput): TransferTarget | null {
  if (state === 'searching') return null;
  const leaf = leaves.filter((l) => l.state === state && l.queueId != null).at(-1);
  if (leaf) return { queueId: leaf.queueId!, want: leaf.want ?? null };
  // A server before 7.9.0 names no queue row on its progress: the unit's newest transfer stands in.
  if (!leaves.some((l) => l.queueId === undefined)) return null;
  const units = i.scope === 'episode' || i.scope === 'item' ? [i.unit, i.parent] : [i.unit];
  const newest = units.flatMap((u) => u?.transfer ?? []).sort((a, b) => time(b.at) - time(a.at))[0];
  return newest?.queueId != null ? { queueId: newest.queueId, want: unitWant(i.unit) } : null;
}

interface Latest {
  state: AcquisitionState;
  at: number;
  search: LastSearch | null;
  transfer: Transfer | null;
  /** The unit's newest search, whatever came after it: its schedule still says when the next one runs. */
  lastSearch: LastSearch | null;
  viaPack: boolean;
}

/** The newest fact about the unit among its own and (for an episode) its season's searches and transfers. */
function latestEvent(i: AcquisitionInput): Latest | null {
  const events: { at: number; search?: LastSearch; transfer?: Transfer; viaPack: boolean }[] = [];
  const add = (u: UnitAcquisition | null | undefined, viaPack: boolean) => {
    if (u?.lastSearch) events.push({ at: time(u.lastSearch.at), search: u.lastSearch, viaPack });
    if (u?.transfer) events.push({ at: time(u.transfer.at), transfer: u.transfer, viaPack });
  };
  add(i.unit, false);
  if (i.scope === 'episode' || i.scope === 'item') add(i.parent, true);
  events.sort((a, b) => b.at - a.at);
  const lastEvent = events.find((e) => e.search);
  const lastSearch = lastEvent?.search ?? null;
  for (const e of events) {
    if (e.transfer) {
      const state = TRANSFER_STATE[e.transfer.kind];
      // A finished or removed transfer is history: the search that follows it says where the unit stands.
      if (state) return { state, at: e.at, search: null, transfer: e.transfer, lastSearch, viaPack: e.viaPack };
      continue;
    }
    const s = e.search!;
    if (s.outcome === 'grabbed') continue;
    const state: AcquisitionState = s.found > 0 && s.outcome === 'none' ? 'none_matched' : 'found_none';
    return { state, at: e.at, search: s, transfer: null, lastSearch, viaPack: e.viaPack };
  }
  // Only grabs and finished transfers remain: nothing is in flight, the last search still says when.
  return lastEvent ? { state: 'never', at: lastEvent.at, search: null, transfer: null, lastSearch, viaPack: lastEvent.viaPack } : null;
}

interface Flight {
  phase: ProgressPhase;
  state: AcquisitionState;
  transfer: TransferTarget | null;
  percent: number | null;
  eta: number;
  /** The search made in place of a dropped release names its queue row. */
  replacing: boolean;
}

function leafState(leaves: DownloadLeaf[], i: AcquisitionInput): Flight | null {
  if (!leaves.length) return null;
  const fold = foldLeaves(leaves);
  const phase = fold.state || 'active';
  return {
    phase,
    state: PHASE_STATE[phase],
    replacing: leaves.some((l) => l.state === 'searching' && l.queueId != null),
    transfer: transferOf(leaves, fold.state, i),
    percent: fold.percent,
    eta: leaves.reduce((a, l) => Math.max(a, l.eta ?? 0), 0),
  };
}

const text = (key: string, params: Record<string, unknown> = {}, count: number | null = null): AcquisitionText => ({ key, params, count });
const k = (state: string, part: string, admin: boolean, variant = '') => `acquisition.${state}.${part}${variant}${admin ? '' : '_viewer'}`;

const GRAB_ACTIONS: ReadonlySet<AcquisitionActionId> = new Set(['search', 'manual_search', 'view_releases', 'details', 'history']);
/** On a transfer, these both read the release and act on the queue. */
const GRAB_AND_QUEUE_ACTIONS: ReadonlySet<AcquisitionActionId> = new Set(['search', 'manual_search', 'import_detail']);
const QUEUE_ACTIONS: ReadonlySet<AcquisitionActionId> = new Set(['cancel', 'cancel_pack', 'change_release', 'retry_import', 'manual_import']);

function actionsOf(state: AcquisitionState, i: AcquisitionInput, ctx: { viaPack: boolean; found: number; transfer: TransferTarget | null }): AcquisitionAction[] {
  if (i.interactive === false) return [];
  const a = (id: AcquisitionActionId, lead: boolean, icon: string, labelKey = `acquisition.action.${id}`, params?: Record<string, unknown>): AcquisitionAction => ({
    id,
    lead,
    icon,
    labelKey,
    ...(params ? { params } : {}),
  });
  /** A button that needs the state's transfer: none without it. */
  const on = (...args: Parameters<typeof a>): AcquisitionAction[] => (ctx.transfer ? [{ ...a(...args), transfer: ctx.transfer }] : []);
  const unit = i.scope === 'episode' || i.scope === 'season' || i.scope === 'item' || i.editableProfile === false;
  const { canGrab: grab, canManageQueue: manage } = i;
  const keep = (list: AcquisitionAction[]) =>
    list.filter((x) => (x.transfer && GRAB_AND_QUEUE_ACTIONS.has(x.id) ? grab && manage : QUEUE_ACTIONS.has(x.id) ? manage : GRAB_ACTIONS.has(x.id) ? grab : x.id === 'monitor' ? i.canMonitor : x.id === 'edit_profile' ? i.canEditProfile : true));
  const search = a('search', true, 'Zap');
  if (state === 'requested' && i.canApprove) return [a('approve', true, 'Check')];
  if (!grab && !manage) {
    if (state === 'unmonitored') return i.canRequest ? [a('request', true, 'Plus')] : [];
    if (['never', 'found_none', 'none_matched', 'failed', 'import_failed'].includes(state) && !i.watching) return [a('notify', true, 'Bell')];
    return [];
  }
  return keep(adminActions());
  function adminActions(): AcquisitionAction[] {
  switch (state) {
    case 'unmonitored':
      return [a('monitor', true, 'Bookmark'), a('manual_search', false, 'List')];
    case 'unprofiled':
      return unit ? [] : [a('edit_profile', true, 'Gem', 'acquisition.action.choose_profile')];
    case 'never':
    case 'found_none':
      return [search, a('manual_search', false, 'List')];
    case 'none_matched':
      return [a('view_releases', true, 'List', 'acquisition.action.view_releases', { count: ctx.found }), ...(unit ? [] : [a('edit_profile', false, 'Gem')])];
    case 'queued':
    case 'paused':
    case 'downloading': {
      const pack = on('cancel_pack', false, 'CircleX', 'acquisition.action.cancel_pack', { count: i.seasonEpisodeCount ?? 0 });
      if (ctx.viaPack) return [a('view_season', false, 'Layers'), ...on('details', false, 'Info'), ...pack];
      return [
        ...on('details', false, 'Info'),
        ...on('search', false, 'Zap', 'acquisition.action.search_replace'),
        ...on('manual_search', false, 'List'),
        ...(i.scope === 'season' ? pack : on('cancel', false, 'CircleX')),
      ];
    }
    case 'stalled':
      return [...on('change_release', false, 'RefreshCw'), ...on('details', false, 'Info')];
    case 'failed':
      return [a('search', true, 'Zap', 'acquisition.action.search_other'), ...on('import_detail', false, 'Info', 'acquisition.action.details'), a('manual_search', false, 'List'), a('history', false, 'History')];
    case 'import_failed':
      return [
        ...on('retry_import', true, 'RefreshCw'),
        ...(manage ? on('import_detail', false, 'Info', 'acquisition.action.details') : on('details', false, 'Info')),
        ...on('manual_import', false, 'FolderOpen'),
        ...on('change_release', false, 'Ban', 'acquisition.action.blocklist'),
      ];
    default:
      return [];
  }
  }
}

/** The one derivation of where a title or unit stands in its acquisition, from the server status, the live progress and the viewer.
 *  Every hero, unit row, card and list reads this; nothing else decides a state. */
export function describeAcquisition(i: AcquisitionInput, fmt: AcquisitionFormat): AcquisitionView {
  const now = i.now ?? Date.now();
  const { own, pack } = inScope(i);
  const leaves = own.length ? own : pack;
  const flight = leafState(leaves, i);

  if (i.hasFile) {
    // An upgrade in flight keeps the chip; a search or a stale transfer says nothing about a unit that has its file.
    if (!flight || flight.state === 'searching') return HIDDEN_ACQUISITION_VIEW;
    return { ...build(flight.state, i, fmt, now, { flight, viaPack: !own.length && pack.length > 0, latest: null }), compact: true, actions: [] };
  }

  const viaPack = !own.length && pack.length > 0;
  if (flight) return build(flight.state, i, fmt, now, { flight, viaPack, latest: null });
  if (i.awaitingMetadata) return build('awaiting_metadata', i, fmt, now, { flight: null, viaPack: false, latest: null });

  const latest = latestEvent(i);
  if (latest && (latest.state === 'failed' || latest.state === 'import_failed')) {
    return build(latest.state, i, fmt, now, { flight: null, viaPack: latest.viaPack, latest });
  }
  if (i.request) return build('requested', i, fmt, now, { flight: null, viaPack: false, latest });
  if (i.profiled === false && i.monitored) return build('unprofiled', i, fmt, now, { flight: null, viaPack: false, latest: null });
  if (i.airDate && time(i.airDate) > now) return build('upcoming', i, fmt, now, { flight: null, viaPack: false, latest });
  if (!i.monitored) return build('unmonitored', i, fmt, now, { flight: null, viaPack: false, latest });
  if (!latest) return build('never', i, fmt, now, { flight: null, viaPack: false, latest });
  return build(latest.state, i, fmt, now, { flight: null, viaPack: latest.viaPack, latest });
}

function build(
  state: AcquisitionState,
  i: AcquisitionInput,
  fmt: AcquisitionFormat,
  now: number,
  src: { flight: Flight | null; viaPack: boolean; latest: Latest | null },
): AcquisitionView {
  const admin = i.canGrab;
  const layout = LAYOUT[state];
  const { flight, latest } = src;
  const search = latest?.search ?? null;
  const failed = latest?.transfer?.queueId;
  const transfer = flight ? flight.transfer : failed != null ? { queueId: failed, want: unitWant(i.unit) } : null;
  const when = latest && Number.isFinite(latest.at) ? fmt.when(new Date(latest.at).toISOString()) : '';
  const scheduled = (search ?? latest?.lastSearch)?.nextAt;
  const nextAt = scheduled && Date.parse(scheduled) > now ? scheduled : null;
  const next = nextAt ? fmt.when(nextAt) : '';
  const reasons = search?.rejections.length ? fmt.reasons(search.rejections) : '';
  const percent = flight?.percent ?? null;
  const etaS = flight && flight.eta > 0 && flight.eta < 8640000 ? flight.eta : 0;
  const percentText = percent != null ? fmt.percent(percent) : '';
  const params: Record<string, unknown> = {
    percent: percentText,
    pct: percentText ? ` · ${percentText}` : '',
    eta: etaS ? fmt.duration(etaS) : '',
    left: etaS ? ` · ${fmt.left(etaS)}` : '',
    when,
    next,
    reasons,
    why: reasons ? ` (${reasons})` : '',
    found: search?.found ?? 0,
    season: i.seasonNumber ?? '',
    count: i.seasonEpisodeCount ?? 0,
    user: i.request?.userName ?? '',
    date: state === 'upcoming' && i.airDate ? fmt.date(i.airDate) : '',
  };

  // An episode inside its season's pack has its own wording.
  const family = state === 'downloading' && src.viaPack ? 'pack' : state;
  const variant = (part: 'line' | 'short'): string => {
    if (!admin) return state === 'downloading' && !etaS ? '_soon' : '';
    if (state === 'requested') return part === 'line' && !i.request?.userName ? '_nouser' : '';
    if (state === 'never' && latest) return part === 'line' && next ? '_searched_next' : '_searched';
    const failing = state === 'found_none' || state === 'none_matched' || state === 'failed';
    return part === 'line' && failing && next ? '_next' : '';
  };
  // Only the admin's none_matched line says how many releases were rejected.
  const found = state === 'none_matched' && admin ? (search?.found ?? 0) : null;
  const line = text(k(family, 'line', admin, variant('line')), params, found);
  const short = text(k(family, 'short', admin, variant('short')), params);

  const busy = state === 'searching' || state === 'importing';
  const chip: AcquisitionChip | null = flight
    ? {
        labelKey: qbStateLabelKey(flight.phase),
        params: null,
        percent: flight.state === 'downloading' ? percent : null,
        badgeClass: qbStateBadgeClass(flight.phase),
        busy,
      }
    : null;

  return {
    state,
    tone: layout.tone,
    icon: layout.icon,
    spin: layout.spin ?? false,
    line,
    short,
    actions: actionsOf(state, i, { viaPack: src.viaPack, found: search?.found ?? 0, transfer }),
    transfer,
    percent,
    bar: flight ? (busy ? 'busy' : (percent ?? 'busy')) : null,
    replacing: flight?.replacing || (i.incomplete !== false && i.unit?.transfer?.kind === 'blocklisted'),
    viaPack: src.viaPack,
    compact: false,
    chip,
  };
}

/** The compact form of a view for a row's glyph column: a ring with a percent, a spinner while busy, else the state's icon. */
export interface AcquisitionGlyph {
  kind: 'progress' | 'spinner' | 'icon';
  percent: number | null;
  /** Key of the `icons` registry. */
  icon: string;
  tone: AcquisitionTone;
}

/** Null where the row has nothing to draw: a unit that has its file or is not wanted. */
export function acquisitionGlyph(v: AcquisitionView): AcquisitionGlyph | null {
  if (v.state === 'available' || v.state === 'unmonitored') return null;
  const kind = v.percent && v.state === 'downloading' ? 'progress' : v.spin || ['queued', 'downloading', 'importing'].includes(v.state) ? 'spinner' : 'icon';
  return { kind, percent: kind === 'progress' ? v.percent : null, icon: v.icon, tone: v.tone };
}

/** A view that deserves the viewer's attention at a glance: a failure, a stall, a search that found nothing. */
export function needsAttention(v: AcquisitionView): boolean {
  return v.tone === 'warning' || v.tone === 'error';
}

/** A season pack worth showing: in flight or failing. A search or its outcome counts only in place of a dropped release, never a routine one. */
export function packWorth(v: AcquisitionView): boolean {
  if (v.compact) return false;
  if (['searching', 'found_none', 'none_matched'].includes(v.state)) return v.replacing;
  return ['queued', 'downloading', 'paused', 'stalled', 'importing', 'failed', 'import_failed'].includes(v.state);
}

/** A season pack on its way. */
export function packActive(v: AcquisitionView): boolean {
  return packWorth(v) && v.bar !== null && v.state !== 'stalled';
}

/** A view worth a line of the series summary: in flight or failing, not merely waiting. */
export function worthSummary(v: AcquisitionView): boolean {
  return !v.compact && !['available', 'never', 'unmonitored', 'upcoming', 'requested', 'awaiting_metadata'].includes(v.state);
}
