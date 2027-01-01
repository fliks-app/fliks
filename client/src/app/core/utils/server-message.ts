import type { TranslateService } from '@ngx-translate/core';

/** Optional top-level fields of an API error body, next to `message`. */
export interface ServerErrorKey {
  key?: string;
  params?: Record<string, unknown>;
  code?: string;
  limit?: number;
  periodDays?: number;
  resetsAt?: string;
}

/** Refusals the API names by `code`, or by its whole message: the i18n key of each. */
const LIMIT_CODE_KEYS: Record<string, string> = {
  stream_user_at_capacity: 'errors.stream_user_at_capacity',
  transcode_user_at_capacity: 'errors.transcode_user_at_capacity',
  download_quota_reached: 'errors.download_quota_reached',
  downloads_not_allowed: 'errors.downloads_not_allowed',
  above_caps: 'errors.above_caps',
  transcode_at_capacity: 'errors.transcode_at_capacity',
  downloads_at_capacity: 'errors.downloads_at_capacity',
  playback_node_unavailable: 'errors.playback_node_unavailable',
  video_conversion_off: 'errors.video_conversion_off',
  share_at_capacity: 'share.public.full',
  share_stopped: 'share.public.stopped',
  share_nothing_to_play: 'errors.share_nothing_to_play',
  share_not_allowed: 'errors.share_not_allowed',
};

function limitCodeMessage(message: unknown, body: ServerErrorKey | null | undefined, translate: TranslateService): string | null {
  const key = LIMIT_CODE_KEYS[body?.code ?? String(message)];
  if (!key) return null;
  const lang = translate.currentLang?.() || 'en';
  const resetsAt = body!.resetsAt ? new Date(body!.resetsAt).toLocaleDateString(lang, { dateStyle: 'medium' }) : '';
  return translate.instant(key, { limit: body!.limit, periodDays: body!.periodDays, resetsAt });
}

/** What a server-supplied message should read as: a translation key (the API keeps user-facing copy English-only), an English sentence,
 *  or validation messages; an unknown key must not reach the user raw. */
export function translatedServerMessage(
  message: unknown,
  translate: TranslateService,
  body?: ServerErrorKey | null,
): string | null {
  const byCode = limitCodeMessage(message, body, translate);
  if (byCode) return byCode;
  if (typeof body?.key === 'string' && body.key) {
    const byKey = translate.instant(body.key, body.params);
    if (byKey !== body.key) return byKey;
  }
  if (Array.isArray(message)) return message.join(', ');
  if (typeof message !== 'string' || !message) return null;
  const translated = translate.instant(message);
  return translated !== message ? translated : message;
}

/** The same rule for a component holding an `HttpErrorResponse`, with its own fallback key. */
export function serverMessage(
  err: unknown,
  translate: TranslateService,
  fallbackKey: string,
): string {
  const body = (err as { error?: { message?: unknown } & ServerErrorKey })?.error;
  return (
    translatedServerMessage(body?.message, translate, body) ??
    pluginErrorMessage(body, translate) ??
    translate.instant(fallbackKey)
  );
}

/** A plugin route answers `{error:{key,detail}}`; its keys are merged into the catalogue on install. */
export function pluginErrorMessage(body: unknown, translate: TranslateService): string | null {
  const e = (body as { error?: { key?: unknown; detail?: unknown } } | null | undefined)?.error;
  if (typeof e?.key !== 'string' || !e.key) return null;
  const translated = translate.instant(e.key, { detail: e.detail });
  if (translated !== e.key) return translated;
  return typeof e.detail === 'string' && e.detail ? e.detail : null;
}
