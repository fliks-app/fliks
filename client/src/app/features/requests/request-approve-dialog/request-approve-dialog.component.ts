import { Component, inject, signal, viewChild } from '@angular/core';
import { kindOf } from '../../../core/media-kinds';
import { LibrariesApiService, type LibrarySummary } from '../../../core/services/api/libraries-api.service';
import { ProfilesService } from '../../../core/services/api/profiles.service';
import { RequestsService, type FliksRequestRow } from '../../../core/services/api/requests.service';
import { RequestEditFlow } from '../request-flows';
import { RequestEditModalComponent } from '../request-edit-modal/request-edit-modal.component';

/** Approves pending requests from outside the requests page: a video's approval goes through the edit dialog, other kinds directly. */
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

  private readonly modal = viewChild(RequestEditModalComponent);
  protected readonly qualityProfiles = signal<{ id: number; name: string }[]>([]);
  protected readonly languageProfiles = signal<{ id: number; name: string }[]>([]);
  private readonly libraries = signal<LibrarySummary[]>([]);
  protected readonly edit = new RequestEditFlow(() => this.modal(), () => this.libraries());

  private settle: ((done: boolean) => void) | null = null;

  /** Approves the requests in turn, a video's one once its dialog is saved; a dismissed dialog skips that request. Resolves true when one was approved. */
  async approve(ids: number[]): Promise<boolean> {
    let any = false;
    for (const id of ids) {
      const row = await this.requests.get(id);
      if (kindOf(row.mediaType).families.includes('video')) any = (await this.ask(row)) || any;
      else {
        await this.requests.approve(id);
        any = true;
      }
    }
    return any;
  }

  private async ask(row: FliksRequestRow): Promise<boolean> {
    if (!this.libraries().length) await this.loadChoices();
    return new Promise((resolve) => {
      this.settle = resolve;
      this.edit.open(row, 'approve');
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
      await this.requests.approve(row.id, this.edit.approveBody(row));
      this.finish(true);
    } finally {
      this.edit.saving.set(false);
    }
  }

  protected dismiss(): void {
    this.finish(false);
  }

  private finish(done: boolean): void {
    this.edit.close();
    this.settle?.(done);
    this.settle = null;
  }
}
