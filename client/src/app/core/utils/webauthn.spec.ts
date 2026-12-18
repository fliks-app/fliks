import { describe, expect, it } from 'vitest';
import { b64urlToBuffer, bufferToB64url, credentialToJson } from './webauthn';

describe('webauthn helpers', () => {
  it('round-trips base64url without padding', () => {
    const bytes = new Uint8Array([251, 255, 254, 0, 1]);
    const s = bufferToB64url(bytes);
    expect(s).toBe('-__-AAE');
    expect(new Uint8Array(b64urlToBuffer(s))).toEqual(bytes);
  });

  it('builds an assertion JSON by hand when toJSON is missing', () => {
    const b = (n: number) => new Uint8Array([n]).buffer;
    const cred = {
      id: 'abc',
      rawId: b(1),
      type: 'public-key',
      getClientExtensionResults: () => ({}),
      response: { clientDataJSON: b(2), authenticatorData: b(3), signature: b(4), userHandle: null },
    } as unknown as PublicKeyCredential;
    const json = credentialToJson(cred) as { rawId: string; response: { signature: string; userHandle: null } };
    expect(json.rawId).toBe('AQ');
    expect(json.response.signature).toBe('BA');
    expect(json.response.userHandle).toBeNull();
  });
});
