import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { provideTranslateService } from '@ngx-translate/core';
import { describe, expect, it, vi } from 'vitest';
import { StreamingSettingsComponent } from './streaming';
import { SettingsApiService } from '../../../core/services/api/settings-api.service';
import { StreamingApiService } from '../../../core/services/api/streaming-api.service';
import { StreamsApiService } from '../../../core/services/api/streams-api.service';
import { AuthService } from '../../../core/services/auth.service';
import { ConfirmationService } from '../../../core/services/confirmation.service';
import { ToastService } from '../../../core/services/toast.service';

async function render(supported: boolean, stored: Record<string, string>) {
  const setBulk = vi.fn(async (_: Record<string, string>) => {});
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      provideTranslateService(),
      { provide: SettingsApiService, useValue: { getAll: async () => stored, setBulk } },
      {
        provide: StreamingApiService,
        useValue: { getTonemapAlgos: async () => ({ available: ['auto', 'opencl'] }), getEffectiveSettings: async () => null },
      },
      { provide: StreamsApiService, useValue: { transcodeCacheStats: async () => ({ entries: 0, bytes: 0 }) } },
      { provide: AuthService, useValue: { hasServerFeature: () => supported } },
      { provide: ConfirmationService, useValue: {} },
      { provide: ToastService, useValue: { success: () => {} } },
    ],
  });
  const fixture = TestBed.createComponent(StreamingSettingsComponent);
  await vi.waitFor(() => expect(fixture.componentInstance.loading()).toBe(false));
  await fixture.whenStable();
  const el: HTMLElement = fixture.nativeElement;
  const text = () => el.textContent!;
  return { component: fixture.componentInstance, el, text, setBulk };
}

const CONVERSION_ONLY = ['auto_crop', 'burn_in_styled', 'qsv_preset', 'tonemap_algo', 'tonemap_curve'];

describe('StreamingSettingsComponent, video conversion', () => {
  it('comes first, and an empty value reads as unlimited', async () => {
    const { component, el, text } = await render(true, { streaming_video_conversion_max: '' });
    expect(el.querySelector('label')!.textContent).toContain('settings.streaming.video_conversion');
    expect(component.videoConversion()).toBe('unlimited');
    for (const key of CONVERSION_ONLY) expect(text()).toContain(`settings.streaming.${key}`);
  });

  it('off hides what only shapes a conversion and keeps the stored values', async () => {
    const { component, el, text, setBulk } = await render(true, {
      streaming_video_conversion_max: 'off',
      streaming_auto_quality_mode: 'abr',
      streaming_qsv_preset: 'slow',
    });
    for (const key of CONVERSION_ONLY) expect(text()).not.toContain(`settings.streaming.${key}`);
    // A remux is throttled too.
    expect(text()).toContain('settings.streaming.throttle_enabled');
    expect(el.querySelector<HTMLOptionElement>('option[value="abr"]')!.disabled).toBe(true);
    await component.save();
    expect(setBulk.mock.calls[0][0]).toMatchObject({
      streaming_video_conversion_max: 'off',
      streaming_auto_quality_mode: 'abr',
      streaming_qsv_preset: 'slow',
    });
  });

  it('is hidden and not saved on a server without it', async () => {
    const { component, text, setBulk } = await render(false, { streaming_video_conversion_max: 'off' });
    expect(text()).not.toContain('settings.streaming.video_conversion');
    expect(text()).toContain('settings.streaming.qsv_preset');
    await component.save();
    expect(setBulk.mock.calls[0][0]).not.toHaveProperty('streaming_video_conversion_max');
  });
});
