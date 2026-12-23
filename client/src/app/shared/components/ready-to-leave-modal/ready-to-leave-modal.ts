import { Component, ElementRef, ViewChild, computed, inject, signal } from '@angular/core';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../icons';
import { ModalComponent } from '../modal';
import { ModalFooterComponent } from '../modal-footer';
import { ModalHeaderComponent } from '../modal-header';
import { NetworkService } from '../../../core/services/network.service';
import { ToastService } from '../../../core/services/toast.service';
import { TripPlanService, type TripPool } from '../../../core/services/trip-plan.service';
import type { TripPick, TripPlan } from '../../../core/services/trip-plan';
import { nothingStartedKey } from '../../../core/services/download-status';
import { hoursMinutes } from '../../../core/utils/player.utils';
import { formatBytes } from '../../utils/download-format';

/** "Ready to leave": how long away, what to take for it, one button. */
@Component({
  selector: 'app-ready-to-leave-modal',
  imports: [ModalComponent, ModalHeaderComponent, ModalFooterComponent, TranslatePipe, LucideDynamicIcon],
  templateUrl: './ready-to-leave-modal.html',
})
export class ReadyToLeaveModalComponent {
  private readonly trips = inject(TripPlanService);
  private readonly network = inject(NetworkService);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);

  protected readonly icons = icons;
  protected readonly formatBytes = formatBytes;
  protected readonly hoursMinutes = hoursMinutes;
  protected readonly HOURS = [2, 5, 10, 20] as const;

  @ViewChild('dialog', { read: ElementRef }) private dialog!: ElementRef<HTMLDialogElement>;

  protected readonly hours = signal<number>(5);
  protected readonly plan = signal<TripPlan | null>(null);
  protected readonly state = signal<'loading' | 'ready' | 'offline' | 'error'>('loading');
  protected readonly freeBytes = signal<number | null>(null);
  private readonly unticked = signal<ReadonlySet<number>>(new Set());

  protected readonly chosen = computed(() => (this.plan()?.picks ?? []).filter((p) => !this.unticked().has(p.mediaFileId)));
  protected readonly totalBytes = computed(() => this.chosen().reduce((n, p) => n + (p.bytes ?? 0), 0));
  protected readonly coveredSeconds = computed(() => {
    const plan = this.plan();
    if (!plan) return 0;
    return plan.seconds - plan.picks.filter((p) => this.unticked().has(p.mediaFileId)).reduce((n, p) => n + p.secondsLeft, 0);
  });

  private pool: TripPool | null = null;
  /** Only the last plan asked for is drawn. */
  private asked = 0;

  async open(): Promise<void> {
    this.pool = null;
    this.plan.set(null);
    this.unticked.set(new Set());
    this.dialog.nativeElement.showModal();
    if (this.network.reach() !== 'online') return this.state.set('offline');
    await this.replan();
  }

  protected async pickHours(hours: number): Promise<void> {
    this.hours.set(hours);
    await this.replan();
  }

  private async replan(): Promise<void> {
    const asked = ++this.asked;
    this.state.set('loading');
    try {
      const pool = this.pool ?? (await this.trips.load());
      const plan = await this.trips.plan(pool, this.hours() * 3600);
      if (asked !== this.asked) return;
      this.pool = pool;
      this.freeBytes.set(pool.freeBytes);
      this.plan.set(plan);
      this.state.set('ready');
    } catch {
      if (asked === this.asked) this.state.set('error');
    }
  }

  protected isTicked(pick: TripPick): boolean {
    return !this.unticked().has(pick.mediaFileId);
  }

  protected toggle(pick: TripPick): void {
    this.unticked.update((set) => {
      const next = new Set(set);
      if (!next.delete(pick.mediaFileId)) next.add(pick.mediaFileId);
      return next;
    });
  }

  protected close(): void {
    this.dialog.nativeElement.close();
  }

  protected async start(): Promise<void> {
    const targets = this.chosen();
    this.close();
    // Announced up front: the downloads are created one by one, which takes a while.
    this.toast.success(this.translate.instant('downloads.trip.started'));
    const { started, failed, skipped } = await this.trips.start(targets);
    if (failed) this.toast.error(this.translate.instant('downloads.error'));
    else if (!started) this.toast.info(this.translate.instant(nothingStartedKey(skipped, targets.length)));
  }
}
