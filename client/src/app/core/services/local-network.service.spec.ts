import { TestBed } from '@angular/core/testing';
import { TranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { DeviceService } from './device.service';
import { LocalNetworkDeniedError, LocalNetworkService } from './local-network.service';
import { ToastService } from './toast.service';
import { hideSplash } from '../utils/splash';

const { plugin } = vi.hoisted(() => ({ plugin: { needsPermission: vi.fn(), requestPermission: vi.fn(), checkPermission: vi.fn(), openSettings: vi.fn() } }));
vi.mock('@capacitor/app', () => ({ App: { addListener: vi.fn() } }));
vi.mock('@capacitor/core', () => ({ Capacitor: { getPlatform: () => 'android' }, registerPlugin: () => plugin }));

void hideSplash(async () => {});

describe('LocalNetworkService', () => {
  const warning = vi.fn();
  const notify = vi.fn();
  let tv = false;
  let service: LocalNetworkService;

  beforeEach(() => {
    vi.resetAllMocks();
    tv = false;
    TestBed.configureTestingModule({
      providers: [
        { provide: ToastService, useValue: { warning, notify } },
        { provide: TranslateService, useValue: { get: (k: string) => of(k) } },
        { provide: DeviceService, useValue: { isTv: () => tv } },
      ],
    });
    service = TestBed.inject(LocalNetworkService);
  });

  const denied = async () => {
    await new Promise((resolve) => setTimeout(resolve));
  };

  it('resolves the host natively and never prompts for a public one', async () => {
    plugin.needsPermission.mockResolvedValue({ needed: false });
    expect(await service.ensureFor('https://fliks.example.com/')).toBe(true);
    expect(plugin.needsPermission).toHaveBeenCalledWith({ host: 'fliks.example.com' });
    expect(plugin.requestPermission).not.toHaveBeenCalled();
  });

  it('strips the brackets of an IPv6 literal', async () => {
    plugin.needsPermission.mockResolvedValue({ needed: false });
    await service.ensureFor('http://[fd00::1]:80');
    expect(plugin.needsPermission).toHaveBeenCalledWith({ host: 'fd00::1' });
  });

  it('asks for a LAN host and accepts the grant', async () => {
    plugin.needsPermission.mockResolvedValue({ needed: true });
    plugin.requestPermission.mockResolvedValue({ granted: true });
    expect(await service.ensureFor('http://nas.lan:4848')).toBe(true);
    expect(plugin.requestPermission).toHaveBeenCalledTimes(1);
    await denied();
    expect(warning).not.toHaveBeenCalled();
  });

  it('explains how to give the permission back', async () => {
    plugin.needsPermission.mockResolvedValue({ needed: true });
    plugin.requestPermission.mockResolvedValue({ granted: false });
    expect(await service.ensureFor('http://192.168.1.10:4848')).toBe(false);
    await denied();
    expect(warning).toHaveBeenCalledWith('local_network.denied', 10_000, expect.objectContaining({ label: 'local_network.open_settings' }));
  });

  it('explains a refusal once per session', async () => {
    plugin.needsPermission.mockResolvedValue({ needed: true });
    plugin.requestPermission.mockResolvedValue({ granted: false });
    expect(await service.ensure()).toBe(false);
    expect(await service.ensure()).toBe(false);
    await denied();
    expect(warning).toHaveBeenCalledTimes(1);
  });

  it('shows a button-less notification on TV', async () => {
    tv = true;
    plugin.needsPermission.mockResolvedValue({ needed: true });
    plugin.requestPermission.mockResolvedValue({ granted: false });
    await service.ensureFor('http://192.168.1.10:4848');
    await denied();
    expect(notify).toHaveBeenCalledWith(expect.objectContaining({ body: 'local_network.denied', tv: true, actions: [] }));
    expect(warning).not.toHaveBeenCalled();
  });

  it('fails a guarded request at once on refusal, without sending it', async () => {
    plugin.needsPermission.mockResolvedValue({ needed: true });
    plugin.requestPermission.mockResolvedValue({ granted: false });
    const request = vi.fn();
    await expect(service.guard('http://nas.lan', request)).rejects.toBeInstanceOf(LocalNetworkDeniedError);
    expect(request).not.toHaveBeenCalled();
    expect(plugin.requestPermission).toHaveBeenCalledTimes(1);
  });

  it('runs a guarded request to a public server without asking', async () => {
    plugin.needsPermission.mockResolvedValue({ needed: false });
    expect(await service.guard('https://media.example.com', () => Promise.resolve('ok'))).toBe('ok');
    expect(plugin.requestPermission).not.toHaveBeenCalled();
  });

  it('tracks the grant and a refusal for good, cleared once granted', async () => {
    plugin.needsPermission.mockResolvedValue({ needed: true });
    plugin.requestPermission.mockResolvedValue({ granted: false, blocked: true });
    await service.ensure();
    expect(service.granted()).toBe(false);
    expect(service.refused()).toBe(true);
    plugin.requestPermission.mockResolvedValue({ granted: true, blocked: false });
    await service.ensure();
    expect(service.granted()).toBe(true);
    expect(service.refused()).toBe(false);
  });

  it('knows a refusal for good from an earlier run at start', async () => {
    TestBed.resetTestingModule();
    plugin.checkPermission.mockResolvedValue({ granted: false, blocked: true });
    TestBed.configureTestingModule({
      providers: [
        { provide: ToastService, useValue: { warning, notify } },
        { provide: TranslateService, useValue: { get: (k: string) => of(k) } },
        { provide: DeviceService, useValue: { isTv: () => tv } },
      ],
    });
    const fresh = TestBed.inject(LocalNetworkService);
    await vi.waitFor(() => expect(fresh.refused()).toBe(true));
    expect(fresh.granted()).toBe(false);
  });

  it('answers an explicit guarded request again after the first explanation', async () => {
    plugin.needsPermission.mockResolvedValue({ needed: true });
    plugin.requestPermission.mockResolvedValue({ granted: false, blocked: false });
    await expect(service.guard('http://10.0.0.1', async () => 1)).rejects.toBeInstanceOf(LocalNetworkDeniedError);
    await denied();
    await expect(service.guard('http://10.0.0.1', async () => 1)).rejects.toBeInstanceOf(LocalNetworkDeniedError);
    await denied();
    expect(warning).toHaveBeenCalledTimes(2);
  });
});
