import { Component, DestroyRef, OnInit, computed, inject, signal } from '@angular/core';
import { takeUntilDestroyed } from '@angular/core/rxjs-interop';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { SettingsApiService } from '../../../core/services/api/settings-api.service';
import { OptimizeService } from '../../../core/services/api/optimize.service';
import { SseService } from '../../../core/services/sse.service';
import { ConfirmationService } from '../../../core/services/confirmation.service';
import { ToastService } from '../../../core/services/toast.service';
import type {
  IssuedWorkerToken,
  NodeSettings,
  NodeState,
  NodeStatus,
  OptimizeWorker,
  PathMapping,
  WorkerDevice,
  WorkerPathAccess,
  WorkerRole,
  WorkerToken,
} from '../../../core/models/optimize';
import { EnabledSwitchComponent } from '../../../shared/components/enabled-switch';
import { InputFieldComponent } from '../../../shared/components/forms/input-field/input-field';
import { SelectFieldComponent } from '../../../shared/components/forms/select-field/select-field';
import { CollapseComponent } from '../../../shared/components/collapse/collapse';
import { ModalComponent } from '../../../shared/components/modal';
import { ModalHeaderComponent } from '../../../shared/components/modal-header';
import { ModalFooterComponent } from '../../../shared/components/modal-footer';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../../shared/icons';

/** The editable part of a token: saved with its own button. Numbers are kept as typed. */
interface Draft {
  access: WorkerPathAccess;
  mappings: PathMapping[];
  role: WorkerRole;
  playbackUrl: string;
  maxSessions: string;
  maxTranscodes: string;
  settings: NodeSettingsDraft;
}

type NodeSettingsDraft = Record<keyof NodeSettings, string>;

export const NODE_NUMBER_SETTINGS = [
  'ffmpegSlots',
  'ortThreads',
  'cacheMaxBytes',
  'cacheTtlMs',
  'jobMinFreeBytes',
] as const;
export const NODE_TEXT_SETTINGS = ['gpuRenderNode', 'openclDevice'] as const;
const NODE_REFRESH_MS = 10_000;
/** Reasons of an `incompatible` node that have their own fix text. */
const NODE_FIXES = [
  'container',
  'opted_out',
  'not_writable',
  'failed',
  'front_version_unpinned',
  'no_artefact',
  'version_mismatch',
];
const emptySettings = (): NodeSettingsDraft => ({
  ffmpegSlots: '',
  gpuRenderNode: '',
  openclDevice: '',
  ortThreads: '',
  cacheMaxBytes: '',
  cacheTtlMs: '',
  optimizePauseRestart: '',
  jobMinFreeBytes: '',
});

function draftOf(t: WorkerToken): Draft {
  const settings = emptySettings();
  for (const [k, v] of Object.entries(t.nodeSettings ?? {})) {
    if (k in settings && v != null) settings[k as keyof NodeSettings] = String(v);
  }
  return {
    access: t.pathAccess,
    mappings: t.pathMappings.map((m) => ({ ...m })),
    role: t.role ?? 'jobs',
    playbackUrl: t.playbackUrl ?? '',
    maxSessions: t.maxSessions == null ? '' : String(t.maxSessions),
    maxTranscodes: t.maxTranscodes == null ? '' : String(t.maxTranscodes),
    settings,
  };
}

/** Settings values as typed; a blank field is left out of the saved map. */
const typed = (m: Record<string, number> | undefined) =>
  Object.fromEntries(Object.entries(m ?? {}).map(([k, v]) => [k, String(v)]));

/** Blank = null (no cap); anything else must be an integer >= 1. */
function cap(v: string): number | null | undefined {
  const x = v.trim();
  if (!x) return null;
  const n = Number(x);
  return Number.isInteger(n) && n >= 1 ? n : undefined;
}

@Component({
  selector: 'app-optimize-workers',
  imports: [
    TranslatePipe,
    EnabledSwitchComponent,
    InputFieldComponent,
    SelectFieldComponent,
    CollapseComponent,
    LucideDynamicIcon,
    ModalComponent,
    ModalHeaderComponent,
    ModalFooterComponent,
  ],
  templateUrl: './optimize-workers.html',
})
export class OptimizeWorkersComponent implements OnInit {
  private readonly api = inject(OptimizeService);
  private readonly settings = inject(SettingsApiService);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);
  private readonly confirmation = inject(ConfirmationService);
  private readonly sse = inject(SseService);
  private readonly destroyRef = inject(DestroyRef);

  readonly loading = signal(true);
  readonly tokens = signal<WorkerToken[]>([]);
  readonly workers = signal<OptimizeWorker[]>([]);
  /** Open rows: a worker's instance, or `t<id>` for a token. */
  readonly expanded = signal<ReadonlySet<string>>(new Set());
  protected readonly icons = icons;
  readonly drafts = signal<Record<number, Draft>>({});
  readonly busy = signal<number | null>(null);
  readonly newName = signal('');
  readonly creating = signal(false);
  readonly issued = signal<IssuedWorkerToken | null>(null);
  readonly publicUrlSet = signal(true);
  readonly origin = window.location.origin;
  readonly roles: WorkerRole[] = ['jobs', 'playback', 'both'];
  readonly numberSettings = NODE_NUMBER_SETTINGS;
  readonly textSettings = NODE_TEXT_SETTINGS;
  readonly helpUrl = 'https://github.com/fliks-app/fliks/blob/main/docs/optimize-workers.md';
  /** `deviceMaxJobs` and `deviceGpuPlaybackBeforePause`, keyed `<scope>/<device>` or a bare id. */
  readonly caps = signal<Record<string, string>>({});
  readonly reserves = signal<Record<string, string>>({});
  readonly gpuReserve = signal(1);
  private readonly savedDevices = signal('');
  readonly devicesDirty = computed(
    () => JSON.stringify([this.caps(), this.reserves()]) !== this.savedDevices(),
  );
  readonly savingDevices = signal(false);

  constructor() {
    this.sse.optimizeEvents.pipe(takeUntilDestroyed()).subscribe((e) => {
      if (e.type !== 'optimize.node_state') return;
      const id = Number(e['tokenId']);
      this.tokens.update((l) =>
        l.map((t) =>
          t.id === id && t.node
            ? {
                ...t,
                node: {
                  ...t.node,
                  state: e['state'] as NodeState,
                  error: (e['error'] as string | undefined) ?? undefined,
                },
              }
            : t,
        ),
      );
      void this.refresh();
    });
  }

  async ngOnInit() {
    await this.load();
    this.loading.set(false);
    const poll = setInterval(() => void this.refresh(), NODE_REFRESH_MS);
    this.destroyRef.onDestroy(() => clearInterval(poll));
  }

  private async load(saved?: number) {
    await Promise.all([this.refresh(saved), this.loadDevices()]);
    try {
      this.publicUrlSet.set(!!(await this.settings.getAll())['public_url']);
    } catch {
      // The global interceptor toasts the reason.
    }
  }

  /** Tokens and workers again, live state included; an unsaved edit stays. */
  private async refresh(saved?: number) {
    try {
      const [tokens, workers] = await Promise.all([this.api.workerTokens(), this.api.workers()]);
      this.tokens.set(tokens);
      this.workers.set(workers);
      const old = this.drafts();
      this.drafts.set(
        Object.fromEntries(
          tokens.map((t) => [
            t.id,
            // An unsaved edit survives the reload that another action triggers.
            t.id !== saved && old[t.id] && this.differs(old[t.id], t) ? old[t.id] : draftOf(t),
          ]),
        ),
      );
    } catch {
      // The global interceptor toasts the reason.
    }
  }

  private async loadDevices() {
    try {
      const s = await this.api.settings();
      this.caps.set(typed(s.deviceMaxJobs));
      this.reserves.set(typed(s.deviceGpuPlaybackBeforePause));
      this.gpuReserve.set(s.gpuPlaybackBeforePause);
      this.savedDevices.set(JSON.stringify([this.caps(), this.reserves()]));
    } catch {
      // The global interceptor toasts the reason.
    }
  }

  /** What a blank field falls back to: the value for every worker, else the default. */
  capDefault(d: WorkerDevice): string {
    return this.caps()[d.id] || String(d.maxJobs);
  }

  reserveDefault(d: WorkerDevice): string {
    return this.reserves()[d.id] || String(this.gpuReserve());
  }

  setCap(key: string, v: string) {
    this.caps.update((m) => ({ ...m, [key]: v }));
  }

  setReserve(key: string, v: string) {
    this.reserves.update((m) => ({ ...m, [key]: v }));
  }

  async saveDevices() {
    const numbers = (m: Record<string, string>) =>
      Object.fromEntries(
        Object.entries(m).flatMap(([k, v]) => (v.trim() === '' ? [] : [[k, Number(v)] as const])),
      );
    const caps = numbers(this.caps());
    const reserves = numbers(this.reserves());
    if (
      [...Object.values(caps), ...Object.values(reserves)].some(
        (n) => !Number.isInteger(n) || n < 0,
      )
    ) {
      this.toast.error(this.translate.instant('settings.optimize.workers.device.invalid'));
      return;
    }
    this.savingDevices.set(true);
    try {
      const s = await this.api.settings();
      const body = { ...s, deviceMaxJobs: caps, deviceGpuPlaybackBeforePause: reserves };
      delete body.paused;
      await this.api.saveSettings(body);
      this.savedDevices.set(JSON.stringify([this.caps(), this.reserves()]));
      this.toast.success(this.translate.instant('settings.optimize.global.saved'));
      await this.refresh();
    } catch {
      // The global interceptor toasts the reason.
    } finally {
      this.savingDevices.set(false);
    }
  }

  draft(t: WorkerToken): Draft {
    return this.drafts()[t.id] ?? draftOf(t);
  }

  private edit(t: WorkerToken, fn: (d: Draft) => Draft) {
    this.drafts.update((all) => ({ ...all, [t.id]: fn(this.draft(t)) }));
  }

  setAccess(t: WorkerToken, access: string) {
    this.edit(t, (d) => ({ ...d, access: access as WorkerPathAccess }));
  }

  setField(t: WorkerToken, key: 'playbackUrl' | 'maxSessions' | 'maxTranscodes', value: string) {
    this.edit(t, (d) => ({ ...d, [key]: value }));
  }

  setRole(t: WorkerToken, role: string) {
    this.edit(t, (d) => ({ ...d, role: role as WorkerRole }));
  }

  setSetting(t: WorkerToken, key: keyof NodeSettings, value: string) {
    this.edit(t, (d) => ({ ...d, settings: { ...d.settings, [key]: value } }));
  }

  addMapping(t: WorkerToken) {
    this.edit(t, (d) => ({ ...d, mappings: [...d.mappings, { from: '', to: '' }] }));
  }

  setMapping(t: WorkerToken, i: number, key: keyof PathMapping, value: string) {
    this.edit(t, (d) => ({
      ...d,
      mappings: d.mappings.map((m, j) => (j === i ? { ...m, [key]: value } : m)),
    }));
  }

  removeMapping(t: WorkerToken, i: number) {
    this.edit(t, (d) => ({ ...d, mappings: d.mappings.filter((_, j) => j !== i) }));
  }

  private differs(d: Draft, t: WorkerToken): boolean {
    return JSON.stringify(d) !== JSON.stringify(draftOf(t));
  }

  dirty(t: WorkerToken): boolean {
    return this.differs(this.draft(t), t);
  }

  async create() {
    const name = this.newName().trim();
    if (!name) return;
    this.creating.set(true);
    try {
      const issued = await this.api.createWorkerToken(name);
      this.issued.set(issued);
      this.expanded.update((open) => new Set(open).add('t' + issued.id));
      this.newName.set('');
      await this.load();
    } catch {
      // The global interceptor toasts the reason.
    } finally {
      this.creating.set(false);
    }
  }

  async copyIssued() {
    const token = this.issued()?.token;
    if (!token) return;
    try {
      await navigator.clipboard.writeText(token);
      this.toast.success(this.translate.instant('common.copied'));
    } catch {
      // Plain-http origins have no clipboard: the token stays selectable on screen.
    }
  }

  async toggle(t: WorkerToken) {
    await this.patch(t, { enabled: !t.enabled });
  }

  async save(t: WorkerToken) {
    const d = this.draft(t);
    const mappings = d.access === 'shared' ? d.mappings : [];
    if (mappings.some((m) => !m.from.trim() || !m.to.trim())) {
      this.toast.error(this.translate.instant('settings.optimize.workers.mapping_invalid'));
      return;
    }
    const body: Parameters<OptimizeService['patchWorkerToken']>[1] = {
      pathAccess: d.access,
      pathMappings: mappings,
      role: d.role,
    };
    if (d.role === 'jobs') {
      Object.assign(body, {
        playbackUrl: null,
        maxSessions: null,
        maxTranscodes: null,
        nodeSettings: {},
      });
    } else {
      const url = d.playbackUrl.trim();
      const maxSessions = cap(d.maxSessions);
      const maxTranscodes = cap(d.maxTranscodes);
      const settings = this.nodeSettingsOf(d.settings);
      if (!url) return this.invalid('node_url_required');
      if (maxSessions === undefined || maxTranscodes === undefined) {
        return this.invalid('node_cap_invalid');
      }
      if (!settings) return this.invalid('node_setting_invalid');
      Object.assign(body, { playbackUrl: url, maxSessions, maxTranscodes, nodeSettings: settings });
    }
    await this.patch(t, body, true);
  }

  private invalid(key: string) {
    this.toast.error(this.translate.instant(`settings.optimize.workers.${key}`));
  }

  /** The typed settings as the API takes them, or null when a number does not parse. */
  private nodeSettingsOf(d: NodeSettingsDraft): NodeSettings | null {
    const out: Record<string, number | string | boolean> = {};
    for (const k of NODE_NUMBER_SETTINGS) {
      const v = d[k].trim();
      if (!v) continue;
      const n = Number(v);
      if (!Number.isInteger(n) || n < 0) return null;
      out[k] = n;
    }
    for (const k of NODE_TEXT_SETTINGS) {
      if (d[k].trim()) out[k] = d[k].trim();
    }
    if (d.optimizePauseRestart) out['optimizePauseRestart'] = d.optimizePauseRestart === 'true';
    return out as NodeSettings;
  }

  private async patch(
    t: WorkerToken,
    body: Parameters<OptimizeService['patchWorkerToken']>[1],
    reset = false,
  ) {
    this.busy.set(t.id);
    try {
      await this.api.patchWorkerToken(t.id, body);
      await this.load(reset ? t.id : undefined);
    } catch {
      // The global interceptor toasts the reason.
    } finally {
      this.busy.set(null);
    }
  }

  async revoke(t: WorkerToken) {
    const ok = await this.confirmation.confirm({
      title: this.translate.instant('common.confirm'),
      message: this.translate.instant('settings.optimize.workers.confirm_revoke', { name: t.name }),
      variant: 'danger',
    });
    if (!ok) return;
    try {
      await this.api.revokeWorkerToken(t.id);
      await this.load();
    } catch {
      // The global interceptor toasts the reason.
    }
  }

  /** The name of the token behind a connected instance, or the local engine. */
  ownerOf(w: OptimizeWorker): string {
    if (w.tokenId == null) return this.translate.instant('settings.optimize.workers.local');
    return this.tokens().find((t) => t.id === w.tokenId)?.name ?? `#${w.tokenId}`;
  }

  toggleOpen(key: string) {
    this.expanded.update((open) => {
      const next = new Set(open);
      if (!next.delete(key)) next.add(key);
      return next;
    });
  }

  hasGpu(w: OptimizeWorker): boolean {
    return w.devices.some((d) => d.id !== 'cpu');
  }

  deviceIds(w: OptimizeWorker): string {
    return w.devices.map((d) => d.id).join(', ');
  }

  seen(iso: string | null): string {
    return iso
      ? new Date(iso).toLocaleString(this.translate.currentLang() || undefined)
      : this.translate.instant('settings.optimize.workers.never');
  }

  isNode(t: WorkerToken): boolean {
    return this.draft(t).role !== 'jobs';
  }

  /** The `FLIKS_NODE_LISTEN` value the node needs: the port of its URL. */
  listenOf(t: WorkerToken): string {
    try {
      const port = new URL(this.draft(t).playbackUrl).port;
      return port ? `0.0.0.0:${port}` : '<addr:port>';
    } catch {
      return '<addr:port>';
    }
  }

  badgeOf(state: NodeState): string {
    switch (state) {
      case 'up':
        return 'badge-success';
      case 'connecting':
      case 'updating':
        return 'badge-warning';
      default:
        return 'badge-error';
    }
  }

  /** Why an `incompatible` node cannot take sessions: the update state first, else the front's error. */
  reasonOf(n: NodeStatus): string | null {
    if (n.state !== 'incompatible') return null;
    return n.update?.state === 'failed' ? 'failed' : (n.update?.reason ?? n.error ?? null);
  }

  /** i18n key of the fix for a node's reason, null when it has no specific one. */
  fixKey(reason: string | null): string | null {
    return reason && NODE_FIXES.includes(reason)
      ? `settings.optimize.workers.node_fix_${reason}`
      : null;
  }
}
