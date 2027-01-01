import { Component, afterNextRender, inject, signal } from '@angular/core';
import { ActivatedRoute, Router } from '@angular/router';
import { TranslateService } from '@ngx-translate/core';
import { COMIC_ARCHIVES } from '../../core/services/api/book-media';
import { ComicsApiService } from '../../core/services/api/comics-api.service';
import type { ComicPageSize } from '../../core/services/api/comics.models';
import { ShareSource } from '../../core/services/playback/share-source';
import type { ShareTitle } from '../../core/services/playback/share.models';
import { ToastService } from '../../core/services/toast.service';
import { ReaderComponent } from '../reader/reader';
import type { ReaderTarget } from '../reader/reader-api.service';
import type { ReaderFormat } from '../reader/reader-features';
import type { ReaderBookInfo } from '../reader/reader-session';

interface Opened {
  format: ReaderFormat;
  title: string;
  target: ReaderTarget;
  info: ReaderBookInfo | null;
  pages: ComicPageSize[];
}

/** `/share/read/:itemId?mediaId=`: the reader on an edition or issue of the share. */
@Component({
  selector: 'app-share-read',
  imports: [ReaderComponent],
  templateUrl: './share-read.html',
})
export class ShareReadComponent {
  private readonly route = inject(ActivatedRoute);
  private readonly router = inject(Router);
  private readonly source = inject(ShareSource);
  private readonly comics = inject(ComicsApiService);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);

  protected readonly opened = signal<Opened | null>(null);
  private readonly mediaId = Number(this.route.snapshot.queryParamMap.get('mediaId'));

  constructor() {
    afterNextRender(() => void this.resolve());
  }

  protected back(): void {
    void this.router.navigate(['/share'], { queryParams: { mediaId: this.mediaId } });
  }

  private async resolve(): Promise<void> {
    try {
      const itemId = Number(this.route.snapshot.paramMap.get('itemId'));
      const opened = await this.find(await this.source.media(this.mediaId), itemId);
      if (!opened) throw new Error('not readable');
      this.opened.set(opened);
    } catch {
      this.toast.error(this.translate.instant('reader.open_failed'));
      this.back();
    }
  }

  private async find(title: ShareTitle, itemId: number): Promise<Opened | null> {
    const issue = title.issues?.find((i) => i.itemId === itemId);
    const edition = title.editions?.find((e) => e.itemId === itemId && e.family === 'text');
    const format = (issue?.format ?? edition?.format)?.toLowerCase();
    const fileId = issue?.mediaFileId ?? edition?.fileIds[0];
    if (!format || !fileId) return null;
    const comic = COMIC_ARCHIVES.includes(format);
    const audio = title.editions?.find((e) => e.family === 'audio');
    return {
      format: comic ? 'comic' : (format as ReaderFormat),
      title: title.title,
      target: { mediaId: title.id, itemId, fileId },
      pages: comic ? await this.comics.pages(itemId) : [],
      info: edition
        ? {
            author: title.authors?.join(', ') ?? '',
            coverUrl: edition.coverUrl ?? title.posterUrl,
            listen: audio ? { itemId: audio.itemId, coverUrl: audio.coverUrl } : null,
          }
        : null,
    };
  }
}
