import { Component, inject, signal, viewChild } from '@angular/core';
import { TranslateService } from '@ngx-translate/core';
import { kindOf } from '../../../core/media-kinds';
import { LibrariesApiService, type LibrarySummary } from '../../../core/services/api/libraries-api.service';
import { ConfirmationService } from '../../../core/services/confirmation.service';
import { MetadataService } from '../../../core/services/api/metadata.service';
import { ProfilesService } from '../../../core/services/api/profiles.service';
import { RequestsService, type FliksRequestRow } from '../../../core/services/api/requests.service';
import { followsByDefault } from '../../../shared/components/add-dialog/add-plan';
import { RequestEditFlow } from '../request-flows';
import { RequestEditModalComponent } from '../request-edit-modal/request-edit-modal.component';

/** Approves pending requests: a video add goes through the edit dialog, a deletion through a confirm, the rest directly. */
@Component({
  selector: 'app-request-approve-dialog',
  imports: [RequestEditModalComponent],
  templateUrl: './request-approve-dialog.component.html',
  host: { class: 'contents' },
})
export class RequestApproveDialogComponent {
  private readonly requests = inject(RequestsService);
  private readonly profilesApi = inject(ProfilesService);
  private readonly librariesApi = inject(LibrariesApiService);
  private readonly metadata = inject(MetadataService);
  private readonly confirmation = inject(ConfirmationService);
  private readonly translate = inject(TranslateService);

  private readonly modal = viewChild(RequestEditModalComponent);
  protected readonly qualityProfiles = signal<{ id: number; name: string }[]>([]);
  protected readonly languageProfiles = signal<{ id: number; name: string }[]>([]);
  private readonly libraries = signal<LibrarySummary[]>([]);
  protected readonly edit = new RequestEditFlow(() => this.modal(), () => this.libraries());

  private settle: ((row: FliksRequestRow | null) => void) | null = null;

  /** Approves the requests in turn, a video's one once its dialog is saved; a dismissed dialog skips that request. Resolves true when one was approved. */
  async approve(ids: number[]): Promise<boolean> {
    let any = false;
    for (const id of ids) any = (await this.approveRow(await this.requests.get(id))) !== null || any;
    return any;
  }

  /** Approves one request: a video add through the edit dialog, a deletion once confirmed, the rest directly with `body`. Resolves the updated row, or null when dismissed. */
  async approveRow(row: FliksRequestRow, body: { wholeAlbum?: boolean } = {}): Promise<FliksRequestRow | null> {
    if (row.kind === 'delete') return (await this.confirmDelete(row)) ? this.requests.approve(row.id) : null;
    if (!kindOf(row.mediaType).families.includes('video')) return this.requests.approve(row.id, body);
    if (!this.libraries().length) await this.loadChoices();
    return new Promise((resolve) => {
      this.settle = resolve;
      this.edit.open(row, 'approve');
      void this.presetFollow(row);
    });
  }

  /** Shows what the approval would apply when the request left "follow new seasons" unset. */
  private async presetFollow(row: FliksRequestRow): Promise<void> {
    if (!kindOf(row.mediaType).hasSeasons || row.followsNewSeasons || row.monitorNewSeasons != null) return;
    const asked = row.seasons ?? [];
    let follow = !asked.length;
    if (asked.length && row.provider && row.externalId) {
      const stubs = await this.metadata.getSeasonStubs(row.provider, row.externalId).catch(() => null);
      follow = !!stubs && followsByDefault(asked, stubs.map((s) => s.seasonNumber));
    }
    if (this.edit.row() === row) this.edit.monitorNewSeasons.set(follow);
  }

  private confirmDelete(row: FliksRequestRow): Promise<boolean> {
    return this.confirmation.confirm({
      title: this.translate.instant('requests.approve_delete_title'),
      message: this.translate.instant('requests.approve_delete_message', { title: row.media?.title || row.title }),
      confirmLabel: this.translate.instant('requests.approve_delete_confirm'),
      variant: 'danger',
    });
  }

  private async loadChoices(): Promise<void> {
    const [qp, lp, libs] = await Promise.all([
      this.profilesApi.getQualityProfiles(),
      this.profilesApi.getLanguageProfiles(),
      this.librariesApi.listMine(),
    ]);
    this.qualityProfiles.set(qp.map((p) => ({ id: p.id, name: p.name })));
    this.languageProfiles.set(lp.map((p) => ({ id: p.id, name: p.name })));
    this.libraries.set(libs);
  }

  protected async submit(): Promise<void> {
    const row = this.edit.row();
    if (!row) return;
    this.edit.saving.set(true);
    try {
      this.finish(await this.requests.approve(row.id, this.edit.approveBody(row)));
    } finally {
      this.edit.saving.set(false);
    }
  }

  protected dismiss(): void {
    this.finish(null);
  }

  private finish(row: FliksRequestRow | null): void {
    this.edit.close();
    this.settle?.(row);
    this.settle = null;
  }
}
