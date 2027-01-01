import type { TranslateService } from '@ngx-translate/core';
import { serverMessage, translatedServerMessage } from './server-message';

/** Knows two keys; anything else comes back unchanged, like ngx-translate does. */
const translate = {
  instant: (key: string, params?: { n?: number }) =>
    key === 'requests.quota_exceeded'
      ? `Quota of ${params?.n} reached`
      : key === 'errors.plugin_timeout' ? 'The plugin took too long' : key === 'fallback.key' ? 'Fallback' : key,
} as TranslateService;

describe('translatedServerMessage', () => {
  it('translates a key the catalogue knows', () => {
    expect(translatedServerMessage('errors.plugin_timeout', translate)).toBe('The plugin took too long');
  });

  it('keeps a plain sentence the backend wrote', () => {
    expect(translatedServerMessage('Username already taken', translate)).toBe('Username already taken');
  });

  it('prefers the body key translated with its params', () => {
    const body = { key: 'requests.quota_exceeded', params: { n: 3 } };
    expect(translatedServerMessage('Quota exceeded', translate, body)).toBe('Quota of 3 reached');
  });

  it('falls back to the message when the body key is unknown', () => {
    expect(translatedServerMessage('Quota exceeded', translate, { key: 'nope.unknown' })).toBe('Quota exceeded');
  });

  it('joins a validation array', () => {
    expect(translatedServerMessage(['too short', 'not a url'], translate)).toBe('too short, not a url');
  });

  it('reports nothing for an absent or non-string message', () => {
    expect(translatedServerMessage(undefined, translate)).toBeNull();
    expect(translatedServerMessage('', translate)).toBeNull();
    expect(translatedServerMessage({ nested: true }, translate)).toBeNull();
  });
});

describe('translatedServerMessage, a code alone', () => {
  it('reads a code that came as the message, without a body', () => {
    expect(() => translatedServerMessage('share_stopped', translate)).not.toThrow();
  });
});

describe('serverMessage', () => {
  it('prefers the translated server message', () => {
    const err = { error: { message: 'errors.plugin_timeout' } };
    expect(serverMessage(err, translate, 'fallback.key')).toBe('The plugin took too long');
  });

  it('falls back when the body carries no message', () => {
    expect(serverMessage({ error: {} }, translate, 'fallback.key')).toBe('Fallback');
    expect(serverMessage(null, translate, 'fallback.key')).toBe('Fallback');
  });

  it("reads a plugin route's {error:{key,detail}} body", () => {
    expect(serverMessage({ error: { error: { key: 'errors.plugin_timeout' } } }, translate, 'fallback.key')).toBe(
      'The plugin took too long',
    );
    expect(
      serverMessage({ error: { error: { key: 'plugin.unknown', detail: 'scoring timed out' } } }, translate, 'fallback.key'),
    ).toBe('scoring timed out');
    expect(serverMessage({ error: { error: { key: 'plugin.unknown' } } }, translate, 'fallback.key')).toBe('Fallback');
  });

  it('names a conversion refusal by its code, over the generic body key', () => {
    const body = { code: 'video_conversion_off', key: 'fallback.key' };
    expect(translatedServerMessage('video_conversion_off', translate, body)).toBe('errors.video_conversion_off');
  });
});
