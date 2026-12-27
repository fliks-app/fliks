import { Pipe, PipeTransform } from '@angular/core';
import type { SearchHit } from '../../core/services/api/metadata.service';
import { kindOf, mediaDetailLink } from '../../core/media-kinds';

/** The hit's page: the library's own for a title it holds, else the add preview. */
@Pipe({ name: 'hitLink' })
export class HitLinkPipe implements PipeTransform {
  transform(row: SearchHit): string[] {
    if (row.existingMediaId) {
      return mediaDetailLink(row.existingMediaType ?? row.mediaType, row.existingMediaId);
    }
    const provider = row.provider ?? 'tmdb';
    const externalId =
      row.externalId ?? (provider === 'tvdb' ? String(row.tvdbId ?? row.tmdbId) : String(row.tmdbId));
    return ['/discover/' + kindOf(row.mediaType).providerSegment, provider, externalId];
  }
}
