import { Component, inject, signal, OnInit } from '@angular/core';
import { TvSelectDirective } from '../../../shared/directives/tv-select.directive';
import { FormsModule } from '@angular/forms';
import { TranslatePipe, TranslateService } from '@ngx-translate/core';
import { DisplaySettingsService, MediaTypeBadgeScope } from '../../../core/services/display-settings.service';
import { DEFAULT_LOCALE, SUPPORTED_LOCALES, resolveInitialLocale } from '../../../core/constants/app-locale';
import { ToggleFieldComponent } from '../../../shared/components/forms/toggle-field/toggle-field';
import { SeasonalService } from '../../../shared/seasonal/seasonal.service';

@Component({
  selector: 'app-display-settings',
  imports: [TvSelectDirective, FormsModule, TranslatePipe, ToggleFieldComponent],
  templateUrl: './display-settings.html',
})
export class DisplaySettingsPageComponent implements OnInit {
  private readonly displaySettings = inject(DisplaySettingsService);
  private readonly translate = inject(TranslateService);
  protected readonly seasonal = inject(SeasonalService);

  readonly homeBackground = signal(true);
  readonly grayUnreleased = signal(true);
  readonly sortTracksByLanguage = signal(false);
  readonly seasonalThemes = signal(true);
  readonly mediaTypeBadge = signal<MediaTypeBadgeScope>('search');
  readonly languageOptions = SUPPORTED_LOCALES;
  /** '' = follow the browser/OS language. */
  readonly language = signal('');

  ngOnInit() {
    const s = this.displaySettings.get();
    this.homeBackground.set(s.homeBackground);
    this.grayUnreleased.set(s.grayUnreleased);
    this.sortTracksByLanguage.set(s.sortTracksByLanguage);
    this.seasonalThemes.set(s.seasonalThemes);
    this.mediaTypeBadge.set(s.mediaTypeBadge);
    this.language.set(s.language);
  }

  onHomeBackgroundChange(value: boolean) {
    this.homeBackground.set(value);
    this.displaySettings.save({ homeBackground: value });
  }

  onGrayUnreleasedChange(value: boolean) {
    this.grayUnreleased.set(value);
    this.displaySettings.save({ grayUnreleased: value });
  }

  onSortTracksByLanguageChange(value: boolean) {
    this.sortTracksByLanguage.set(value);
    this.displaySettings.save({ sortTracksByLanguage: value });
  }

  onSeasonalThemesChange(value: boolean) {
    this.seasonalThemes.set(value);
    this.displaySettings.save({ seasonalThemes: value });
  }

  onMediaTypeBadgeChange(value: MediaTypeBadgeScope) {
    this.mediaTypeBadge.set(value);
    this.displaySettings.save({ mediaTypeBadge: value });
  }

  onLanguageChange(value: string) {
    if (value === this.language()) return;
    this.language.set(value);
    this.displaySettings.save({ language: value });
    // Switches UI text live; `''` resolves to the browser/OS language. Date/number formatting (`LOCALE_ID`) follows on next launch.
    const lang = resolveInitialLocale();
    // The fallback `en` was loaded empty for a non-English session: fetch the real file before switching to it.
    if (lang === DEFAULT_LOCALE) this.translate.reloadLang(lang).subscribe(() => this.translate.use(lang));
    else this.translate.use(lang);
  }
}
