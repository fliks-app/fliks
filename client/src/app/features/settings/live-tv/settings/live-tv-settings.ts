import { Component, OnInit, WritableSignal, inject, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { TvSelectDirective } from '../../../../shared/directives/tv-select.directive';
import { SettingsApiService } from '../../../../core/services/api/settings-api.service';
import { ToastService } from '../../../../core/services/toast.service';
import { LibrariesApiService, Library } from '../../../../core/services/api/libraries-api.service';
import { LiveTvApiService } from '../../../../core/services/api/livetv-api.service';
import { LiveTvRecordingsService } from '../../../../core/services/live-tv-recordings.service';
import { LiveTvAvailabilityService } from '../../../../core/services/live-tv-availability.service';
import type { MediaType } from '../../../../core/enums/media-type.enum';

type FastZapMode = 'auto' | 'true' | 'false';

/** Mirrors the backend's own `settingInt` helper so the prefilled value matches
 *  what the server actually falls back to for an absent or unparsable key. */
function parseIntOr(raw: string | null | undefined, fallback: number): number {
  const n = raw != null ? Number.parseInt(raw, 10) : Number.NaN;
  return Number.isFinite(n) ? n : fallback;
}

@Component({
  selector: 'app-live-tv-settings',
  imports: [FormsModule, TranslatePipe, TvSelectDirective],
  templateUrl: './live-tv-settings.html',
})
export class LiveTvSettingsComponent implements OnInit {
  private readonly api = inject(SettingsApiService);
  private readonly translate = inject(TranslateService);
  private readonly toast = inject(ToastService);
  private readonly librariesApi = inject(LibrariesApiService);
  private readonly liveTv = inject(LiveTvApiService);
  private readonly availability = inject(LiveTvAvailabilityService);
  protected readonly recordings = inject(LiveTvRecordingsService);

  readonly loading = signal(true);
  readonly loadError = signal(false);
  readonly saving = signal(false);

  readonly guideDaysPast = signal(2);
  readonly guideDaysFuture = signal(7);
  readonly segmentSeconds = signal(2);
  readonly timeshiftMinutes = signal(15);
  readonly channelIdleSeconds = signal(30);
  readonly probeSeconds = signal(3);
  readonly staleStreamDays = signal(7);
  readonly slotReleaseSeconds = signal(15);
  readonly maxViewersPerUser = signal(0);
  readonly fastZap = signal<FastZapMode>('auto');

  readonly seriesLibraries = signal<Library[]>([]);
  readonly movieLibraries = signal<Library[]>([]);
  readonly restrictedLibraries = signal<Library[]>([]);
  readonly seriesLibrary = signal('');
  readonly movieLibrary = signal('');
  readonly restrictedLibrary = signal('');
  readonly hasRestrictedGroup = signal(false);
  readonly padBefore = signal(2);
  readonly padAfter = signal(5);

  /** Only the keys the admin actually touched are sent, so an untouched field
   *  never overwrites a value another session (or an env var upstream) set. */
  private readonly dirtyKeys = new Set<string>();

  async ngOnInit() {
    await this.load();
  }

  async load(): Promise<void> {
    this.loading.set(true);
    this.loadError.set(false);
    try {
      const map = await this.api.getAll();
      this.guideDaysPast.set(parseIntOr(map['livetv_guide_days_past'], 2));
      this.guideDaysFuture.set(parseIntOr(map['livetv_guide_days_future'], 7));
      this.segmentSeconds.set(parseIntOr(map['livetv_segment_seconds'], 2));
      this.timeshiftMinutes.set(parseIntOr(map['livetv_timeshift_minutes'], 15));
      this.channelIdleSeconds.set(parseIntOr(map['livetv_channel_idle_seconds'], 30));
      this.probeSeconds.set(parseIntOr(map['livetv_probe_seconds'], 3));
      this.staleStreamDays.set(parseIntOr(map['livetv_stale_stream_days'], 7));
      this.slotReleaseSeconds.set(parseIntOr(map['livetv_slot_release_seconds'], 15));
      this.maxViewersPerUser.set(parseIntOr(map['livetv_max_viewers_per_user'], 0));
      const rawFastZap = map['livetv_fast_zap'];
      this.fastZap.set(rawFastZap === 'true' || rawFastZap === 'false' ? rawFastZap : 'auto');
      await this.availability.refresh();
      if (this.recordings.supported()) await this.loadRecording(map);
    } catch {
      this.loadError.set(true);
    } finally {
      this.loading.set(false);
    }
  }

  private async loadRecording(map: Record<string, string | null>): Promise<void> {
    this.seriesLibrary.set(map['livetv_recording_series_library'] ?? '');
    this.movieLibrary.set(map['livetv_recording_movie_library'] ?? '');
    this.restrictedLibrary.set(map['livetv_recording_restricted_library'] ?? '');
    this.padBefore.set(parseIntOr(map['livetv_recording_pad_before'], 2));
    this.padAfter.set(parseIntOr(map['livetv_recording_pad_after'], 5));
    const [libraries, groups] = await Promise.all([this.librariesApi.list(), this.liveTv.getRestrictedGroups()]);
    const holds = (...types: MediaType[]) => libraries.filter((l) => types.some((t) => l.mediaTypes.includes(t)));
    this.seriesLibraries.set(holds('series'));
    this.movieLibraries.set(holds('movie'));
    this.restrictedLibraries.set(holds('series', 'movie'));
    this.hasRestrictedGroup.set(groups.groups.length > 0);
  }

  setLibrary(target: WritableSignal<string>, key: string, value: string): void {
    target.set(value);
    this.touch(key);
  }

  touch(key: string): void {
    this.dirtyKeys.add(key);
  }

  /** Mirrors the backend parse (fraction truncated, NaN falls back). `min`
   *  defaults to 0; segment length and timeshift pass 1, since 0 breaks playback. */
  setInt(target: WritableSignal<number>, key: string, raw: number | null, min = 0): void {
    if (raw == null || !Number.isFinite(raw) || raw < min) return;
    target.set(Math.trunc(raw));
    this.touch(key);
  }

  setFastZap(mode: FastZapMode): void {
    this.fastZap.set(mode);
    this.touch('livetv_fast_zap');
  }

  async save(): Promise<void> {
    this.saving.set(true);
    try {
      const changes = this.buildChanges();
      if (Object.keys(changes).length > 0) {
        await this.api.setBulk(changes);
      }
      this.dirtyKeys.clear();
      void this.availability.refresh();
      this.toast.success(this.translate.instant('liveTv.admin.settings.saved'));
    } catch { /* interceptor */ } finally { this.saving.set(false); }
  }

  /** "auto" sends `null`, which clears the override row instead of storing the
   *  literal string "auto": the backend only ever reads "true"/"false"/absent. */
  private buildChanges(): Record<string, string | null> {
    const changes: Record<string, string | null> = {};
    const set = (key: string, value: string | null) => {
      if (this.dirtyKeys.has(key)) changes[key] = value;
    };
    set('livetv_guide_days_past', String(this.guideDaysPast()));
    set('livetv_guide_days_future', String(this.guideDaysFuture()));
    set('livetv_segment_seconds', String(this.segmentSeconds()));
    set('livetv_timeshift_minutes', String(this.timeshiftMinutes()));
    set('livetv_channel_idle_seconds', String(this.channelIdleSeconds()));
    set('livetv_probe_seconds', String(this.probeSeconds()));
    set('livetv_stale_stream_days', String(this.staleStreamDays()));
    set('livetv_slot_release_seconds', String(this.slotReleaseSeconds()));
    set('livetv_max_viewers_per_user', String(this.maxViewersPerUser()));
    set('livetv_fast_zap', this.fastZap() === 'auto' ? null : this.fastZap());
    set('livetv_recording_series_library', this.seriesLibrary() || null);
    set('livetv_recording_movie_library', this.movieLibrary() || null);
    set('livetv_recording_restricted_library', this.restrictedLibrary() || null);
    set('livetv_recording_pad_before', String(this.padBefore()));
    set('livetv_recording_pad_after', String(this.padAfter()));
    return changes;
  }
}
