import { provideZonelessChangeDetection } from '@angular/core';
import { TestBed } from '@angular/core/testing';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { AuthService } from '../../core/services/auth.service';
import { FakeAppliance } from './fake-appliance.testing';
import examples from './messages.json';
import { ApplianceState } from './protocol';
import { ApplianceSetupSession } from './appliance-setup.session';
import { APPLIANCE_TRANSPORT } from './appliance-transport';

const second = () => vi.advanceTimersByTimeAsync(1000);

function setup() {
  const appliance = new FakeAppliance();
  const auth = {
    pairingLookup: vi.fn(async (_code: string) => ({ pairingId: 'p1' })),
    pairingApprove: vi.fn(async (_code: string, _pairingId: string) => undefined),
  };
  TestBed.configureTestingModule({
    providers: [
      provideZonelessChangeDetection(),
      ApplianceSetupSession,
      { provide: APPLIANCE_TRANSPORT, useValue: appliance },
      { provide: AuthService, useValue: auth },
    ],
  });
  const session = TestBed.inject(ApplianceSetupSession);
  return { appliance, auth, session };
}

const command = { cmd: 'setup', server: 'https://fliks.example.org', lang: 'fr', name: 'Salon' } as const;

describe('ApplianceSetupSession', () => {
  beforeEach(() => vi.useFakeTimers());
  afterEach(() => vi.useRealTimers());

  it('shows every example state of the appliance', async () => {
    const phases = ['form', 'form', 'working', 'form', 'working', 'confirm', 'done'];
    for (const [i, state] of (examples.states as ApplianceState[]).entries()) {
      TestBed.resetTestingModule();
      const { appliance, session } = setup();
      appliance.state = state;
      void session.choose('appliance-1');
      await second();
      expect([state.step, session.phase()]).toEqual([state.step, phases[i]]);
      expect(session.error()).toBe(state.error ?? null);
      session.stop();
    }
  });

  it('sends the form once taken, and approves the code without asking twice', async () => {
    const { appliance, auth, session } = setup();
    void session.choose('appliance-1');
    await second();
    appliance.dropWrites = 1;
    await session.send(command, '4821');
    expect(session.phase()).toBe('working');
    await second();
    expect(appliance.written).toHaveLength(1);
    expect(appliance.written[0]).toMatchObject(command);

    appliance.state = { ...appliance.state, step: 'approve', code: '012345' };
    await second();
    await second();
    expect(auth.pairingLookup).toHaveBeenCalledWith('012345');
    expect(auth.pairingApprove).toHaveBeenCalledTimes(1);
    expect(auth.pairingApprove).toHaveBeenCalledWith('012345', 'p1');

    appliance.state = { ...appliance.state, step: 'done', code: undefined };
    await second();
    expect(session.phase()).toBe('done');
  });

  it('comes back to the form with the error, and tries again', async () => {
    const { appliance, session } = setup();
    void session.choose('appliance-1');
    await second();
    await session.send(command, '4821');
    appliance.state = { ...appliance.state, error: 'wrong_password' };
    await second();
    expect([session.phase(), session.error()]).toEqual(['form', 'wrong_password']);
    await session.send(command, '4821');
    appliance.state = { ...appliance.state, step: 'done' };
    await second();
    expect([session.phase(), session.error()]).toEqual(['done', null]);
    expect(appliance.written.map((c) => c['id'])).toEqual([appliance.written[0]!['id'], (appliance.written[0]!['id'] as number) + 1]);
    session.stop();
  });

  it('asks before signing in an appliance it did not set up, and says a refusal', async () => {
    const { appliance, auth, session } = setup();
    appliance.state = { ...appliance.state, step: 'approve', code: '012345' };
    void session.choose('appliance-1');
    await second();
    expect(session.phase()).toBe('confirm');
    expect(auth.pairingLookup).not.toHaveBeenCalled();
    auth.pairingLookup.mockRejectedValueOnce(new Error('404'));
    await session.approve('4821');
    await second();
    expect([session.phase(), session.error()]).toEqual(['confirm', 'approve']);
    await session.approve('4821');
    expect(auth.pairingApprove).toHaveBeenCalledOnce();
    session.stop();
  });

  it('sends nothing once the number to compare has changed', async () => {
    const { appliance, auth, session } = setup();
    void session.choose('appliance-1');
    await second();
    appliance.dropWrites = 1;
    await session.send(command, '4821');
    appliance.state = { ...appliance.state, check: '0000' };
    await second();
    await second();
    expect([session.phase(), appliance.written]).toEqual(['form', []]);
    appliance.state = { ...appliance.state, step: 'approve', code: '012345' };
    await second();
    expect(session.phase()).toBe('confirm');
    expect(auth.pairingLookup).not.toHaveBeenCalled();
    session.stop();
  });

  it('goes back to the form from a refused sign-in', async () => {
    const { appliance, auth, session } = setup();
    void session.choose('appliance-1');
    await second();
    await session.send(command, '4821');
    auth.pairingLookup.mockRejectedValueOnce(new Error('404'));
    appliance.state = { ...appliance.state, step: 'approve', code: '012345' };
    await second();
    expect([session.phase(), session.error()]).toEqual(['confirm', 'approve']);
    session.edit();
    await second();
    expect([session.phase(), session.error()]).toEqual(['form', null]);
    await session.send(command, '4821');
    await second();
    expect(appliance.written).toHaveLength(2);
    session.stop();
  });

  it('sends and approves nothing without the number on the TV', async () => {
    const { appliance, auth, session } = setup();
    void session.choose('appliance-1');
    await second();
    await session.send(command, '1234');
    await session.send(command);
    appliance.state = { ...appliance.state, step: 'approve', code: '012345' };
    await second();
    await session.approve('1234');
    expect([appliance.written, session.phase()]).toEqual([[], 'confirm']);
    expect(auth.pairingLookup).not.toHaveBeenCalled();
    session.stop();
  });

  it('leaves the appliance to the other phone that sent a command after ours', async () => {
    const { appliance, auth, session } = setup();
    void session.choose('appliance-1');
    await second();
    await session.send(command, '4821');
    await second();
    appliance.state = { ...appliance.state, id: 7, step: 'approve', code: '012345' };
    await second();
    await second();
    expect([appliance.written.length, session.phase()]).toEqual([1, 'confirm']);
    expect(auth.pairingLookup).not.toHaveBeenCalled();
    session.stop();
  });

  it('says out of range when the appliance cannot even be reached', async () => {
    const { appliance, session } = setup();
    appliance.down = true;
    void session.choose('appliance-1');
    await second();
    expect([session.phase(), session.error()]).toEqual(['lost', 'out_of_range']);
  });

  it('rides out a drop, then says the appliance is out of reach', async () => {
    const { appliance, session } = setup();
    void session.choose('appliance-1');
    await second();
    appliance.down = true;
    await vi.advanceTimersByTimeAsync(20_000);
    expect(session.phase()).toBe('form');
    appliance.down = false;
    await second();
    expect(session.error()).toBeNull();

    appliance.down = true;
    await vi.advanceTimersByTimeAsync(62_000);
    expect([session.phase(), session.error()]).toEqual(['lost', 'out_of_range']);
    appliance.down = false;
    void session.follow();
    await second();
    expect(session.phase()).toBe('form');
    session.stop();
  });

  it('does not retry a refused pairing by itself', async () => {
    const { appliance, session } = setup();
    vi.spyOn(appliance, 'read').mockRejectedValue(new Error('refused'));
    const read = vi.spyOn(appliance, 'connect');
    void session.choose('appliance-1');
    await vi.advanceTimersByTimeAsync(10_000);
    expect(read).toHaveBeenCalledOnce();
    expect([session.phase(), session.error()]).toEqual(['lost', 'pairing']);
  });

  it('sends nothing of one appliance to the next', async () => {
    const { appliance, session } = setup();
    appliance.dropWrites = Infinity;
    void session.choose('appliance-1');
    await second();
    await session.send(command, '4821');
    await session.search();
    appliance.dropWrites = 0;
    void session.choose('appliance-2');
    await second();
    expect([session.phase(), appliance.written]).toEqual(['form', []]);
    session.stop();
  });

  it('lists each appliance once, and scans no longer than the page needs it', async () => {
    const { appliance, session } = setup();
    const [near] = appliance.nearby;
    appliance.nearby = [near!, near!, { id: 'appliance-2', name: 'Fliks Box 1234' }];
    await session.search();
    expect([session.found().map((s) => s.id), appliance.scanning]).toEqual([['appliance-1', 'appliance-2'], true]);
    void session.choose('appliance-2');
    await second();
    expect(appliance.scanning).toBe(false);
    await session.search();
    session.stop();
    await second();
    expect(appliance.scanning).toBe(false);
  });

  it('says when Bluetooth is unavailable, and names an app too old for the appliance', async () => {
    const { appliance, session } = setup();
    appliance.noRadio = true;
    await session.search();
    expect([session.phase(), session.error()]).toEqual(['search', 'bluetooth']);
    appliance.state = { ...appliance.state, v: 2 };
    void session.choose('appliance-1');
    await second();
    expect([session.phase(), session.error()]).toEqual(['lost', 'version_app']);
  });
});
