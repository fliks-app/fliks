import { TestBed } from '@angular/core/testing';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { LocalNetworkDeniedError, LocalNetworkService } from './local-network.service';

const { plugin } = vi.hoisted(() => ({ plugin: { needsPermission: vi.fn(), requestPermission: vi.fn(), checkPermission: vi.fn(), openSettings: vi.fn() } }));
vi.mock('@capacitor/app', () => ({ App: { addListener: vi.fn() } }));
vi.mock('@capacitor/core', () => ({ Capacitor: { getPlatform: () => 'android', isNativePlatform: () => false }, registerPlugin: () => plugin }));

describe('LocalNetworkService', () => {
  let service: LocalNetworkService;

  beforeEach(() => {
    vi.resetAllMocks();
    TestBed.configureTestingModule({});
    service = TestBed.inject(LocalNetworkService);
  });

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
    TestBed.configureTestingModule({});
    const fresh = TestBed.inject(LocalNetworkService);
    await vi.waitFor(() => expect(fresh.refused()).toBe(true));
    expect(fresh.granted()).toBe(false);
  });

  it('persists the hidden warning and shows it again on request', async () => {
    expect(service.warningHidden()).toBe(false);
    service.hideWarning();
    expect(service.warningHidden()).toBe(true);
    TestBed.resetTestingModule();
    plugin.checkPermission.mockResolvedValue({ granted: false, blocked: true });
    TestBed.configureTestingModule({});
    const fresh = TestBed.inject(LocalNetworkService);
    await vi.waitFor(() => expect(fresh.warningHidden()).toBe(true));
    fresh.showWarning();
    expect(fresh.warningHidden()).toBe(false);
    expect(localStorage.getItem('fliks.localNetwork.warningHidden')).toBeNull();
  });

  it('keeps a first denial askable and a second one refused for good', async () => {
    plugin.requestPermission.mockResolvedValueOnce({ granted: false, blocked: false }).mockResolvedValueOnce({ granted: false, blocked: true });
    expect(await service.ensure()).toBe(false);
    expect(service.refused()).toBe(false);
    expect(await service.ensure()).toBe(false);
    expect(service.refused()).toBe(true);
  });
});
