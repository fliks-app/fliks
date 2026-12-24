import { describe, expect, it } from 'vitest';
import examples from './messages.json';
import { COMMAND, SERVICE, STATE, ApplianceCommand, VERSION, encodeCommand } from './protocol';

describe('appliance protocol, on the messages shared with the appliance', () => {
  it('names the same service', () => {
    expect([VERSION, SERVICE, COMMAND, STATE]).toEqual([
      examples.version,
      examples.uuids.service,
      examples.uuids.command,
      examples.uuids.state,
    ]);
  });

  it('writes each command as the appliance reads it', () => {
    for (const { v: _, id, ...command } of examples.commands) {
      const written = JSON.parse(encodeCommand(id, command as ApplianceCommand));
      expect(written).toEqual({ v: VERSION, id, ...command });
    }
  });
});
