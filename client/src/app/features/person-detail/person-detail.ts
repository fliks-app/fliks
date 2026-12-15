import {
  Component,
  signal,
  computed,
  inject,
  OnInit,
  effect,
  untracked,
} from '@angular/core';
import { ActivatedRoute, RouterLink } from '@angular/router';
import { TranslatePipe } from '@ngx-translate/core';
import {
  PersonsApiService,
  PersonDetail,
} from '../../core/services/api/persons-api.service';
import { MetadataEditorService } from '../../core/services/metadata-editor.service';
import { NavbarService } from '../../core/services/navbar.service';
import { ServerVersionService, SERVER_SINCE } from '../../core/services/server-version.service';
import { catalogLink } from '../../core/utils/catalog-link';
import { MediaCardComponent } from '../../shared/components/media-card/media-card';
import { MediaLinkPipe } from '../../core/pipes/media-link.pipe';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../shared/icons';
import { PersonHeaderComponent } from '../../shared/components/person-header/person-header';
import { PersonBooksComponent } from './person-books';
import { FollowToggleComponent } from '../../shared/components/follow-toggle/follow-toggle';
import { RowSkeletonComponent } from '../../shared/components/row-skeleton/row-skeleton';

@Component({
  selector: 'app-person-detail',
  imports: [RowSkeletonComponent, MediaCardComponent, MediaLinkPipe,
    PersonBooksComponent, PersonHeaderComponent, FollowToggleComponent, TranslatePipe, RouterLink, LucideDynamicIcon],
  templateUrl: './person-detail.html',
})
export class PersonDetailComponent implements OnInit {
  protected readonly icons = icons;

  private readonly route = inject(ActivatedRoute);
  private readonly personsApi = inject(PersonsApiService);
  private readonly navbar = inject(NavbarService);
  private readonly editor = inject(MetadataEditorService);
  private readonly serverVersion = inject(ServerVersionService);
  protected readonly canEdit = this.editor.canEdit;

  readonly detail = signal<PersonDetail | null>(null);
  readonly loading = signal(true);
  readonly id = Number(this.route.snapshot.paramMap.get('id'));
  /** `?role=author|narrator` opens the book view of the person. */
  readonly bookRole = (['author', 'narrator'] as const).find(
    (r) => r === this.route.snapshot.queryParamMap.get('role'),
  );

  /** The one link to the catalog page of this person or author, on a server that has it. */
  protected readonly catalog = computed(() => {
    const p = this.detail()?.person;
    if (!p || this.bookRole === 'narrator' || !this.serverVersion.supports(SERVER_SINCE.catalogPages)) return null;
    return catalogLink(this.bookRole ? 'author' : 'person', p.externalIds, p.name);
  });

  private seenSaved = this.editor.saved();
  private readonly savedEffect = effect(() => {
    const n = this.editor.saved();
    if (n === this.seenSaved) return;
    this.seenSaved = n;
    untracked(() => void this.load(this.id));
  });

  ngOnInit() {
    this.load(this.id);
  }

  protected edit(): void {
    const p = this.detail()?.person;
    if (p) this.editor.open({ kind: 'person', person: { id: p.id, name: p.name, avatarUrl: p.avatarUrl, biography: p.biography } });
  }

  goBack() {
    this.navbar.goBack(['/persons']);
  }

  private async load(id: number) {
    this.loading.set(true);
    try {
      const detail = await this.personsApi.getOne(id);
      this.detail.set(detail);
    } finally {
      this.loading.set(false);
    }
  }
}
