import { Component, inject, signal } from '@angular/core';
import { RequestWatchComponent } from '../../requests/request-watch/request-watch.component';
import type { RelatedMedia } from '../../../core/services/api/media.service';
import { LikesApiService } from '../../../core/services/api/likes-api.service';
import { TranslatePipe } from '@ngx-translate/core';
import { DetailHeroComponent } from '../../../shared/components/detail-hero/detail-hero';
import { DetailSectionComponent } from '../../../shared/components/detail-section/detail-section';
import { DownloadQualityModalComponent } from '../../../shared/components/download-quality-modal/download-quality-modal';
import { MediaFileInfoComponent } from '../../../shared/components/media-file-info';
import { MediaInfoExtraComponent } from '../../../shared/components/media-info-extra/media-info-extra';
import { SubtitlesModalComponent } from '../../../shared/components/subtitles-modal/subtitles-modal';
import { LikeController } from '../../../shared/utils/like-controller';
import { MediaCastComponent } from '../components/media-cast/media-cast.component';
import { RelatedRowComponent } from '../components/related-row/related-row.component';
import { VideoWorkBase } from '../video-work';
import { AcquisitionStatusComponent } from '../../../shared/components/acquisition-status/acquisition-status';
import { afterViewTransition } from '../../../shared/utils/view-transition';

/** The page of a movie, rendered by the media detail shell for the `movie` kind. */
@Component({
  selector: 'app-movie-work',
  imports: [
    AcquisitionStatusComponent,
    RequestWatchComponent,
    TranslatePipe,
    DetailHeroComponent,
    DetailSectionComponent,
    DownloadQualityModalComponent,
    MediaCastComponent,
    MediaFileInfoComponent,
    MediaInfoExtraComponent,
    RelatedRowComponent,
    SubtitlesModalComponent,
  ],
  templateUrl: './movie-work.component.html',
  host: { class: 'flex flex-col' },
})
export class MovieWorkComponent extends VideoWorkBase {
  protected readonly like = new LikeController(
    { media: () => this.media(), episodeMode: () => false, focusedEpisode: () => null },
    inject(LikesApiService),
  );
  protected readonly similar = signal<RelatedMedia[]>([]);

  protected override onTitleChange(): void {
    this.similar.set([]);
  }

  protected override loadRelated(id: number): void {
    this.paintThenRefresh((opts) =>
      this.mediaService.getSimilar(id, opts).then(afterViewTransition).then((s) => this.media().id === id && this.similar.set(s)),
    );
  }
}
