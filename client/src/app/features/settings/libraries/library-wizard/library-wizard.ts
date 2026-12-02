import {
  Component,
  OnInit,
  inject,
  signal,
  viewChild,
} from '@angular/core';
import { Router, RouterLink } from '@angular/router';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { LucideDynamicIcon } from '@lucide/angular';
import { icons } from '../../../../shared/icons';
import { UsersApiService, UserRow } from '../../../../core/services/api/users-api.service';
import {
  ProfilesService,
  QualityProfile,
  LanguageProfile,
} from '../../../../core/services/api/profiles.service';
import { ToastService } from '../../../../core/services/toast.service';
import { SERVER_SINCE, ServerVersionService } from '../../../../core/services/server-version.service';
import { LibraryDetailState } from '../library-detail/library-detail.state';
import { LibraryFormFieldsComponent } from '../library-detail/library-form-fields/library-form-fields';
import { LibraryUserPickerComponent } from '../library-detail/library-user-picker/library-user-picker';
import { LibraryWizardMediaComponent } from './library-wizard-media';

@Component({
  selector: 'app-library-wizard',
  imports: [
    RouterLink,
    TranslatePipe,
    LibraryFormFieldsComponent,
    LibraryUserPickerComponent,
    LibraryWizardMediaComponent, LucideDynamicIcon,
  ],
  templateUrl: './library-wizard.html',
  providers: [LibraryDetailState],
})
export class LibraryWizardComponent implements OnInit {
  protected readonly icons = icons;

  private readonly usersApi = inject(UsersApiService);
  private readonly profilesApi = inject(ProfilesService);
  private readonly router = inject(Router);
  private readonly toast = inject(ToastService);
  private readonly translate = inject(TranslateService);
  private readonly version = inject(ServerVersionService);
  readonly state = inject(LibraryDetailState);

  private readonly mediaStep = viewChild<LibraryWizardMediaComponent>('mediaStep');

  readonly step = signal(1);

  async ngOnInit() {
    const [users, qp, lp] = await Promise.all([
      this.usersApi.list().catch(() => [] as UserRow[]),
      this.profilesApi.getQualityProfiles().catch(() => [] as QualityProfile[]),
      this.profilesApi.getLanguageProfiles().catch(() => [] as LanguageProfile[]),
    ]);
    this.state.users.set(users);
    this.state.qualityProfiles.set(qp);
    this.state.languageProfiles.set(lp);
  }

  next() {
    if (this.step() === 1 && !this.state.validate()) return;
    this.step.update((s) => s + 1);
  }

  back() {
    if (this.step() > 1) this.step.update((s) => s - 1);
  }

  /** Nothing is written before this: the scan of step 3 ran against a bare path. */
  async submit() {
    const media = this.mediaStep();
    if (!media?.scanned()) return;

    const id = await this.state.create();
    if (!id) return;
    // The server imports in the background; the library page reports it over SSE.
    void media
      .importAll(id)
      .then((queued) => {
        if (queued > 0) {
          const view = this.version.supports(SERVER_SINCE.tasks)
            ? [{
                label: this.translate.instant('settings.libraries.scan_queued_view'),
                run: () => void this.router.navigate(['/admin/system/activity'], { queryParams: { tab: 'live' } }),
              }]
            : [];
          this.toast.success(
            this.translate.instant('settings.libraries.scan_queued', { count: queued }),
            8000,
            ...view,
          );
        }
      })
      .catch(() => undefined);
    void this.router.navigate(['/admin/settings/libraries', id, 'media']);
  }

  canSubmit(): boolean {
    return !!this.mediaStep()?.scanned() && !this.state.saving();
  }
}
