import { TestBed } from '@angular/core/testing';
import { TranslateService } from '@ngx-translate/core';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { ReleaseGrabController } from '../../features/media-detail/release-grab-controller';
import type { AcquisitionAction, AcquisitionActionId } from '../../shared/utils/acquisition-status';
import { AcquisitionApiService } from '../services/api/acquisition-api.service';
import { AuthService } from '../services/auth.service';
import { ConfirmationService } from '../services/confirmation.service';
import { ServerVersionService } from '../services/server-version.service';
import { ToastService } from '../services/toast.service';
import { WantsStore } from './acquisition';
import { AcquisitionActionsService } from './acquisition-actions.service';
import { AcquisitionModalsService } from './acquisition-modals.service';

const ctx = { base: { mediaId: 4, kind: 'series' as const, level: 'group' as const, groupId: 2, itemId: null } };
const action = (id: AcquisitionActionId, queueId?: number): AcquisitionAction => ({
  id,
  lead: false,
  labelKey: '',
  icon: 'Info',
  ...(queueId ? { transfer: { queueId, want: null } } : {}),
});

describe('AcquisitionActionsService', () => {
  const row = { id: 9, state: 'queued', sourceTitle: 'Release' };
  const api = { queue: vi.fn(async () => [{ id: 1 }, row]), cancel: vi.fn(async () => {}) };
  const grabs = { grabBest: vi.fn(), search: vi.fn() };
  const toast = { warning: vi.fn(), success: vi.fn() };
  let service: AcquisitionActionsService;
  let modals: AcquisitionModalsService;
  let serverIsOld = false;

  beforeEach(() => {
    vi.clearAllMocks();
    serverIsOld = false;
    TestBed.configureTestingModule({
      providers: [
        AcquisitionActionsService,
        { provide: ServerVersionService, useValue: { supports: () => !serverIsOld } },
        { provide: AcquisitionApiService, useValue: api },
        { provide: ReleaseGrabController, useValue: grabs },
        { provide: WantsStore, useValue: { wantsOf: () => [] } },
        { provide: ConfirmationService, useValue: { confirm: async () => true } },
        { provide: ToastService, useValue: toast },
        { provide: AuthService, useValue: { hasPermission: () => true } },
        { provide: TranslateService, useValue: { instant: (k: string) => k } },
      ],
    });
    service = TestBed.inject(AcquisitionActionsService);
    modals = TestBed.inject(AcquisitionModalsService);
    modals.close();
  });

  it('opens, cancels and replaces the transfer the action names', async () => {
    await service.run(action('details', 9), ctx);
    expect(modals.current()).toEqual({ kind: 'transfer', row });
    await service.run(action('cancel_pack', 9), ctx);
    expect(api.cancel).toHaveBeenCalledWith(9, false);
    await service.run(action('search', 9), ctx);
    expect(grabs.grabBest).toHaveBeenCalledWith(ctx.base, [], 9);
    expect(toast.warning).not.toHaveBeenCalled();
  });

  it('another release is one call: the server searches it', async () => {
    await service.run(action('change_release', 9), ctx);
    expect(api.cancel).toHaveBeenCalledWith(9, true, true);
    expect(grabs.grabBest).not.toHaveBeenCalled();
  });

  it('searches itself on a server whose removal does not', async () => {
    serverIsOld = true;
    await service.run(action('change_release', 9), ctx);
    expect(grabs.grabBest).toHaveBeenCalledWith(ctx.base, []);
  });

  it('a search with no transfer replaces nothing and reads no queue', async () => {
    await service.run(action('search'), ctx);
    expect(grabs.grabBest).toHaveBeenCalledWith(ctx.base, [], undefined);
    expect(api.queue).not.toHaveBeenCalled();
  });

  it('says so when the transfer ended between the render and the press', async () => {
    await service.run(action('details', 3), ctx);
    expect(modals.current()).toBeNull();
    expect(toast.warning).toHaveBeenCalledTimes(1);
  });

  it('opens the detail of a failed transfer, whose row is closed', async () => {
    await service.run(action('import_detail', 3), ctx);
    expect(modals.current()).toMatchObject({ kind: 'import_detail', queueId: 3, row: null });
    expect(toast.warning).not.toHaveBeenCalled();
  });
});
