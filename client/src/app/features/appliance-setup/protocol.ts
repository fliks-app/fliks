/** The messages of the appliance's `PROTOCOL.md`; `messages.json` is the copy shared with it: change both. */
export const VERSION = 1;
export const SERVICE = 'b244fda5-077d-4891-8053-845fdc50dd11';
export const COMMAND = 'b39a7a36-c6f0-4bed-9dac-ff650a0d7005';
export const STATE = '2db70bf7-23d1-4c96-9c49-f9f416c49bd3';

export type ApplianceError =
  | 'wrong_password'
  | 'network_not_found'
  | 'no_address'
  | 'join_failed'
  | 'server_unreachable'
  | 'code_expired'
  | 'version'
  | 'no_space'
  | 'download_failed'
  | 'start_failed';

export interface ApplianceNetwork {
  ssid: string;
  signal: number;
  secure: boolean;
}

export interface ApplianceState {
  v: number;
  /** The last command the appliance took. */
  id: number;
  step: 'ready' | 'joining' | 'downloading' | 'starting' | 'checking' | 'approve' | 'done';
  check: string;
  ethernet: boolean;
  wifi?: string;
  nets: ApplianceNetwork[];
  code?: string;
  error?: ApplianceError;
  /** The appliance can be the server itself. */
  host?: boolean;
  /** Percent, while `downloading`. */
  pct?: number;
  /** The appliance's own server, and the code its first account asks for; without the code it has accounts. */
  url?: string;
  setup?: string;
}

export type ApplianceCommand =
  | { cmd: 'scan' }
  | {
      cmd: 'setup';
      /** Left out with `host`. */
      server?: string;
      host?: true;
      lang: string;
      name: string;
      wifi?: { ssid: string; password?: string; hidden?: boolean };
    };

export function encodeCommand(id: number, command: ApplianceCommand): string {
  // A command past 512 bytes would be refused for ever.
  const name = command.cmd === 'setup' ? [...command.name].slice(0, 32).join('') : undefined;
  return JSON.stringify({ v: VERSION, id, ...command, ...(name === undefined ? {} : { name }) });
}
