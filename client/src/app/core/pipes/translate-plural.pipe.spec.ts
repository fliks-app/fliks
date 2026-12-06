import { describe, expect, it } from 'vitest';
import type { TranslateService } from '@ngx-translate/core';
import de from '../../../../public/i18n/de.json';
import en from '../../../../public/i18n/en.json';
import es from '../../../../public/i18n/es.json';
import fr from '../../../../public/i18n/fr.json';
import it_ from '../../../../public/i18n/it.json';
import pt from '../../../../public/i18n/pt.json';
import { translatePlural } from './translate-plural.pipe';

const fake = (lang: string) =>
  ({
    currentLang: () => lang,
    fallbackLang: () => 'en',
    instant: (key: string, p: { count: number }) => `${key}:${p.count}`,
  }) as unknown as TranslateService;

describe('translatePlural', () => {
  it('follows each language rule for zero and one', () => {
    expect(translatePlural(fake('fr'), 'k', 0)).toBe('k_one:0');
    expect(translatePlural(fake('fr'), 'k', 1)).toBe('k_one:1');
    expect(translatePlural(fake('fr'), 'k', 2)).toBe('k_other:2');
    expect(translatePlural(fake('en'), 'k', 0)).toBe('k_other:0');
    expect(translatePlural(fake('en'), 'k', 1)).toBe('k_one:1');
  });

  it.each(Object.entries({ de, en, es, fr, it: it_, pt }))('%s requests.tracks_of is pluralised on the total', (_lang, { requests }) => {
    for (const k of ['tracks_of_one', 'tracks_of_other'] as const) {
      expect(requests[k]).toContain('{{done}}');
      expect(requests[k]).toContain('{{count}}');
    }
  });
});
