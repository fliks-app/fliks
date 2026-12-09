import { TestBed } from '@angular/core/testing';
import { TranslateService } from '@ngx-translate/core';
import { of } from 'rxjs';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { LocalNetworkService, isLocalNetworkHost } from './local-network.service';
import { ToastService } from './toast.service';

const { plugin } = vi.hoisted(() => ({ plugin: { status: vi.fn(), requestPermission: vi.fn(), openSettings: vi.fn() } }));
vi.mock('@capacitor/core', () => ({ Capacitor: { getPlatform: () => 'android' }, registerPlugin: () => plugin }));

describe('isLocalNetworkHost', () => {
  it.each(['http://192.168.1.10:4848', 'http://10.0.0.2', 'http://172.20.1.1', 'http://169.254.1.1', 'https://nas.local', 'http://nas:4848', 'http://[fd00::1]:80'])(
    '%s is on the LAN',
    (url) => expect(isLocalNetworkHost(url)).toBe(true),
  );
  it.each(['https://fliks.example.com', 'http://172.32.0.1', 'http://8.8.8.8', 'http://localhost:4200', 'not a url'])('%s is not', (url) =>
    expect(isLocalNetworkHost(url)).toBe(false),
  );
});

describe('LocalNetworkService', () => {
  const warning = vi.fn();
  let service: LocalNetworkService;

  beforeEach(() => {
    vi.resetAllMocks();
    TestBed.configureTestingModule({
      providers: [
        { provide: ToastService, useValue: { warning } },
        { provide: TranslateService, useValue: { get: (k: string) => of(k) } },
      ],
    });
    service = TestBed.inject(LocalNetworkService);
  });

  it('never prompts for a public server', async () => {
    await service.ensureFor('https://fliks.example.com');
    expect(plugin.status).not.toHaveBeenCalled();
  });

  it('asks once for a LAN server and accepts the grant', async () => {
    plugin.status.mockResolvedValue({ permission: 'prompt' });
    plugin.requestPermission.mockResolvedValue({ permission: 'granted' });
    expect(await service.ensureFor('http://192.168.1.10:4848')).toBe(true);
    expect(plugin.requestPermission).toHaveBeenCalledTimes(1);
    expect(warning).not.toHaveBeenCalled();
  });

  it('explains how to give the permission back when it is denied', async () => {
    plugin.status.mockResolvedValue({ permission: 'prompt' });
    plugin.requestPermission.mockResolvedValue({ permission: 'denied' });
    expect(await service.ensureFor('http://192.168.1.10:4848')).toBe(false);
    await vi.waitFor(() => expect(warning).toHaveBeenCalledWith('local_network.denied', 10_000, expect.objectContaining({ label: 'local_network.open_settings' })));
  });

  it('asks after a blocked-looking failure of a name not recognised as local', async () => {
    plugin.status.mockResolvedValue({ permission: 'prompt' });
    plugin.requestPermission.mockResolvedValue({ permission: 'granted' });
    const request = vi.fn().mockRejectedValueOnce({ status: 0 }).mockResolvedValueOnce('ok');
    expect(await service.guard('https://media.example.com', request)).toBe('ok');
    expect(request).toHaveBeenCalledTimes(2);
  });
});
