import { computed, inject, type Signal } from '@angular/core';
import { AcquisitionModalsService } from '../../core/acquisition/acquisition-modals.service';
import { AcquisitionViewService, acquisitionActionContext, type AcquisitionFacts } from '../../core/acquisition/acquisition-view';
import { TvService } from '../../core/services/tv.service';
import type { DetailHeroBadge } from '../../shared/components/detail-hero/detail-hero';

/** The hero chip of an upgrade in flight on a title that has its file, and the modal it opens. Call in an injection context. */
export function heroAcquisitionChip(facts: () => AcquisitionFacts): { badge: Signal<DetailHeroBadge | null>; open: () => void } {
  const views = inject(AcquisitionViewService);
  const modals = inject(AcquisitionModalsService);
  const tv = inject(TvService);
  const badge = computed<DetailHeroBadge | null>(() => {
    const v = views.describe(facts());
    const c = v.compact ? v.chip : null;
    // Non-interactive on TV: a focusable header button would add a second D-pad stop.
    return c && { labelKey: c.labelKey, labelParams: c.params, percent: c.percent, badgeClass: c.badgeClass, busy: c.busy, clickable: !tv.isTv() };
  });
  return { badge, open: () => modals.openDownloadDetail(acquisitionActionContext(facts())) };
}
