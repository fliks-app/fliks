import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { TranslateLoader, provideTranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { describe, expect, it } from 'vitest';
import { AuthService } from '../../core/services/auth.service';
import { ApiKeyScopesComponent, FULL_ACCESS } from './api-key-scopes';

function setup(user: { isAdmin: boolean; permissions: string[] }) {
  const held = new Set(user.permissions);
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService({
        lang: 'en',
        loader: { provide: TranslateLoader, useValue: { getTranslation: () => of({}) } },
      }),
      { provide: AuthService, useValue: { user: () => user, hasPermission: (p: string) => user.isAdmin || held.has(p) } },
    ],
  });
  const fixture = TestBed.createComponent(ApiKeyScopesComponent);
  fixture.detectChanges();
  return { cmp: fixture.componentInstance, fixture };
}

describe('ApiKeyScopesComponent', () => {
  it('offers only what the user holds, plugin grants apart, and no full access', () => {
    const { cmp } = setup({ isAdmin: false, permissions: ['media.read', 'requests.create', 'plugin:acme:thing'] });
    expect(cmp.groups().map((g) => [g.id, g.permissions])).toEqual([
      ['media', ['media.read']],
      ['requests', ['requests.create']],
      ['plugins', ['plugin:acme:thing']],
    ]);
    expect(cmp.isAdmin()).toBe(false);
  });

  it('toggles a scope, and full access replaces the list', () => {
    const { cmp } = setup({ isAdmin: true, permissions: [] });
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

  it('keeps a scope the owner lost listed, removable and never addable', () => {
    const { cmp, fixture } = setup({ isAdmin: false, permissions: ['media.read'] });
    fixture.componentRef.setInput('current', ['media.read', 'media.edit']);
    fixture.componentRef.setInput('selected', ['media.read', 'media.edit']);
    expect(cmp.lost()).toEqual(['media.edit']);
    cmp.toggle('media.edit');
    expect(cmp.selected()).toEqual(['media.read']);
    cmp.toggle('media.edit');
    expect(cmp.selected()).toEqual(['media.read']);
  });

  it('renders the full access of a demoted admin, removable only', () => {
    const { cmp, fixture } = setup({ isAdmin: false, permissions: ['media.read'] });
    fixture.componentRef.setInput('current', [FULL_ACCESS]);
    fixture.componentRef.setInput('selected', [FULL_ACCESS]);
    fixture.detectChanges();
    expect(cmp.showFull()).toBe(true);
    expect(cmp.lost()).toEqual([]);
    cmp.toggleFull();
    expect(cmp.selected()).toEqual([]);
    cmp.toggleFull();
    expect(cmp.selected()).toEqual([]);
    expect(fixture.nativeElement.querySelector('.checkbox-error')).not.toBeNull();
  });
});
