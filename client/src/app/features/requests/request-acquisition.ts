import type { AcquisitionFacts } from '../../core/acquisition/acquisition-view';
import type { FliksRequestRow } from '../../core/services/api/requests.service';

/** What a request row knows of its title's acquisition; null while the request is not linked to a media. */
export function requestAcquisitionFacts(r: FliksRequestRow): AcquisitionFacts | null {
  if (r.mediaId === null) return null;
  return {
    scope: r.mediaType === 'book' ? 'want' : 'title',
    mediaId: r.mediaId,
    mediaType: r.mediaType,
    hasFile: false,
    monitored: true,
    unit: { lastSearch: r.lastSearch ?? null, transfer: null },
  };
}
