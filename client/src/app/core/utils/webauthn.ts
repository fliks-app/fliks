/** WebAuthn glue: the server speaks base64url JSON, the browser ArrayBuffers. */

export const passkeysSupported = (): boolean => !!window.PublicKeyCredential && window.isSecureContext;

export function b64urlToBuffer(s: string): ArrayBuffer {
  const bin = atob(s.replace(/-/g, '+').replace(/_/g, '/').padEnd(Math.ceil(s.length / 4) * 4, '='));
  return Uint8Array.from(bin, (c) => c.charCodeAt(0)).buffer;
}

export function bufferToB64url(buf: ArrayBuffer | ArrayBufferView): string {
  const bytes = ArrayBuffer.isView(buf) ? new Uint8Array(buf.buffer, buf.byteOffset, buf.byteLength) : new Uint8Array(buf);
  return btoa(String.fromCharCode(...bytes)).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

type Json = Record<string, any>; // eslint-disable-line @typescript-eslint/no-explicit-any
type Descriptor = Json & { id: string };
const descriptors = (list?: Descriptor[]) => list?.map((d) => ({ ...d, id: b64urlToBuffer(d.id) }));

export function requestOptions(json: Json): PublicKeyCredentialRequestOptions {
  if (PublicKeyCredential.parseRequestOptionsFromJSON) return PublicKeyCredential.parseRequestOptionsFromJSON(json as never);
  return { ...json, challenge: b64urlToBuffer(json['challenge']), allowCredentials: descriptors(json['allowCredentials']) } as PublicKeyCredentialRequestOptions;
}

export function creationOptions(json: Json): PublicKeyCredentialCreationOptions {
  if (PublicKeyCredential.parseCreationOptionsFromJSON) return PublicKeyCredential.parseCreationOptionsFromJSON(json as never);
  return {
    ...json,
    challenge: b64urlToBuffer(json['challenge']),
    user: { ...json['user'], id: b64urlToBuffer(json['user'].id) },
    excludeCredentials: descriptors(json['excludeCredentials']),
  } as PublicKeyCredentialCreationOptions;
}

export function credentialToJson(c: PublicKeyCredential): Json {
  if (typeof c.toJSON === 'function') return c.toJSON() as Json;
  const r = c.response as AuthenticatorAttestationResponse & AuthenticatorAssertionResponse;
  return {
    id: c.id,
    rawId: bufferToB64url(c.rawId),
    type: c.type,
    authenticatorAttachment: c.authenticatorAttachment,
    clientExtensionResults: c.getClientExtensionResults(),
    response: {
      clientDataJSON: bufferToB64url(r.clientDataJSON),
      ...(r.attestationObject
        ? { attestationObject: bufferToB64url(r.attestationObject), transports: r.getTransports?.() ?? [] }
        : {
            authenticatorData: bufferToB64url(r.authenticatorData),
            signature: bufferToB64url(r.signature),
            userHandle: r.userHandle ? bufferToB64url(r.userHandle) : null,
          }),
    },
  };
}

export async function getPasskey(publicKey: Json, opts: { mediation?: 'conditional'; signal?: AbortSignal } = {}): Promise<Json> {
  const c = await navigator.credentials.get({ publicKey: requestOptions(publicKey), ...opts });
  return credentialToJson(c as PublicKeyCredential);
}

export async function createPasskey(publicKey: Json): Promise<Json> {
  const c = await navigator.credentials.create({ publicKey: creationOptions(publicKey) });
  return credentialToJson(c as PublicKeyCredential);
}

/** A dismissed prompt or an aborted request: nothing to report. */
export const isPasskeyCancel = (e: unknown): boolean =>
  e instanceof DOMException && (e.name === 'NotAllowedError' || e.name === 'AbortError');

/** A short device label for a new passkey; the user renames it later. */
export const passkeyDeviceName = (fallback: string): string =>
  (navigator as Navigator & { userAgentData?: { platform?: string } }).userAgentData?.platform || fallback;
