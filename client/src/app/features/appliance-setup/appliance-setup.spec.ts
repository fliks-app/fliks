import { provideZonelessChangeDetection, signal } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideRouter } from '@angular/router';
import { provideTranslateService } from '@ngx-translate/core';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { AuthService } from '../../core/services/auth.service';
import { ServerConfigService } from '../../core/services/server-config.service';
import { FakeAppliance } from './fake-appliance.testing';
import { ApplianceSetupComponent } from './appliance-setup';
import { APPLIANCE_TRANSPORT } from './appliance-transport';

const second = () => vi.advanceTimersByTimeAsync(1000);

async function open() {
  const appliance = new FakeAppliance();
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideRouter([]),
      provideTranslateService(),
      { provide: APPLIANCE_TRANSPORT, useValue: appliance },
      { provide: AuthService, useValue: { user: signal({ username: 'camille' }) } },
      { provide: ServerConfigService, useValue: { serverUrl: () => 'https://fliks.example.org' } },
    ],
  });
  const fixture = TestBed.createComponent(ApplianceSetupComponent);
  fixture.detectChanges();
  await second();
  const root = fixture.nativeElement as HTMLElement;
  const press = async (label: string) => {
    const button = [...root.querySelectorAll('button')].find((b) => b.textContent!.includes(label))!;
    button.click();
    await second();
  };
  return { appliance, fixture, page: fixture.componentInstance, root, press };
}

describe('ApplianceSetupComponent', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it('enables "Set up" only with the number shown on the TV', async () => {
    const { appliance, fixture, page, root, press } = await open();
    await press('appliance_setup.configure');
    page.pickNetwork('Café');
    fixture.detectChanges();
    const submit = () => root.querySelector<HTMLButtonElement>('button[type=submit]')!;
    expect(submit().disabled).toBe(true);
    page.typed.set('1234');
    await second();
    expect(submit().disabled).toBe(true);
    page.typed.set('4821');
    await second();
    expect(submit().disabled).toBe(false);
    expect(appliance.written).toEqual([]);
  });

  it('shows the name the appliance sends, never a product name of its own', async () => {
    const { page, root, press } = await open();
    expect(root.textContent).toContain('Fliks Box 4821');
    await press('appliance_setup.configure');
    expect(page.name()).toBe('Fliks Box 4821');
  });

  it('keeps the network picked when the appliance falls back to another', async () => {
    const { appliance, page, press } = await open();
    await press('appliance_setup.configure');
    page.pickNetwork('Liveappliance-12AB');
    page.password.set('wrong');
    page.typed.set('4821');
    page.submit();
    appliance.state = { ...appliance.state, wifi: 'Café', error: 'wrong_password' };
    await second();
    await second();
    expect([page.network(), page.page()]).toEqual(['Liveappliance-12AB', 'password']);
  });
});
