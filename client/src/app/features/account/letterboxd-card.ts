import { Component, inject, signal } from '@angular/core';
import { TranslatePipe } from '@ngx-translate/core';
import { TranslatePluralPipe } from '../../core/pipes/translate-plural.pipe';
import { invalidateResource } from '../../core/interceptors/cache.interceptor';
import { ImportsApiService, LetterboxdReport } from '../../core/services/api/imports-api.service';
import { AuthService } from '../../core/services/auth.service';
import { ToggleFieldComponent } from '../../shared/components/forms/toggle-field/toggle-field';

/** Imports the user's own Letterboxd export and lists the films it could not place. */
@Component({
  selector: 'app-letterboxd-card',
  imports: [TranslatePipe, TranslatePluralPipe, ToggleFieldComponent],
  templateUrl: './letterboxd-card.html',
})
export class LetterboxdCardComponent {
  private readonly api = inject(ImportsApiService);
  protected readonly canRequest = inject(AuthService).hasPermission('requests.create');

  readonly requestMissing = signal(false);
  readonly busy = signal(false);
  readonly report = signal<LetterboxdReport | null>(null);

  async importFile(input: HTMLInputElement): Promise<void> {
    const file = input.files?.[0];
    input.value = '';
    if (!file) return;
    this.busy.set(true);
    this.report.set(null);
    try {
      this.report.set(await this.api.importLetterboxd(file, this.requestMissing()));
    } catch {
      // Errors are surfaced by the global HTTP interceptor.
    } finally {
      this.busy.set(false);
      void invalidateResource('/api/playback');
    }
  }
}
