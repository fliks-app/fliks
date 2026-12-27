import { Pipe, PipeTransform } from '@angular/core';
import type { MediaType } from '../enums/media-type.enum';
import { mediaDetailLink } from '../media-kinds';

@Pipe({ name: 'mediaLink' })
export class MediaLinkPipe implements PipeTransform {
  /** The title's page, or its episode's when there is one. */
  transform(type: MediaType, id: number | string, episodeId?: number | null): string[] {
    return episodeId ? ['/series', String(id), 'episode', String(episodeId)] : mediaDetailLink(type, id);
  }
}
