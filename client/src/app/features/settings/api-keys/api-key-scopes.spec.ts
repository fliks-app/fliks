import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { describe, expect, it } from 'vitest';
import { FULL_ACCESS } from '../../../core/permissions';
import { ApiKeyScopesComponent } from './api-key-scopes';

function setup() {
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService({
        lang: 'en',
        loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } },
      }),
    ],
  });
  const fixture = TestBed.createComponent(ApiKeyScopesComponent);
  fixture.detectChanges();
  return { cmp: fixture.componentInstance, fixture };
}

describe('ApiKeyScopesComponent', () => {
  it('offers every core group and the plugin grants apart, including a held one no plugin offers', () => {
    const { cmp, fixture } = setup();
    fixture.componentRef.setInput('pluginGrants', ['plugin:acme:thing']);
    fixture.componentRef.setInput('selected', ['plugin:gone:old', 'media.read']);
    const groups = cmp.groups();
    expect(groups.find((g) => g.id === 'media')?.permissions).toContain('media.edit');
    expect(groups.find((g) => g.id === 'admin')?.permissions).toContain('users.manage');
    expect(groups.at(-1)).toMatchObject({ id: 'plugins', permissions: ['plugin:acme:thing', 'plugin:gone:old'] });
  });

  it('toggles a scope, and full access replaces the list', () => {
    const { cmp } = setup();
    cmp.toggle('media.read');
    expect(cmp.selected()).toEqual(['media.read']);
    cmp.toggle('media.read');
    expect(cmp.selected()).toEqual([]);
    cmp.toggle('media.read');
    cmp.toggleFull();
    expect(cmp.selected()).toEqual([FULL_ACCESS]);
    cmp.toggleFull();
    expect(cmp.selected()).toEqual([]);
  });
});
