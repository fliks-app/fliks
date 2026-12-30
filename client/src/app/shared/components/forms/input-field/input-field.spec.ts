import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideTranslateService } from '@ngx-translate/core';
import { describe, expect, it } from 'vitest';
import { InputFieldComponent } from './input-field';

describe('InputFieldComponent reveal', () => {
  it('shows this field only', async () => {
    TestBed.configureTestingModule({ providers: [provideZonelessChangeDetection(), provideTranslateService()] });
    const field = () => {
      const f = TestBed.createComponent(InputFieldComponent);
      for (const [k, v] of Object.entries({ value: 'x', label: 'l', type: 'password', revealable: true })) f.componentRef.setInput(k, v);
      f.detectChanges();
      return f;
    };
    const [wifi, account] = [field(), field()];
    wifi.nativeElement.querySelector('button').click();
    await wifi.whenStable();
    await account.whenStable();
    expect(wifi.nativeElement.querySelector('input').type).toBe('text');
    expect(account.nativeElement.querySelector('input').type).toBe('password');
  });
});
