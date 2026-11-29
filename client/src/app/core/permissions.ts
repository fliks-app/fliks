import type { TranslateService } from '@ngx-translate/core';

/** The permission of an unlimited admin. */
export const FULL_ACCESS = 'manage:all';

/** The includes a server grants only from `SERVER_SINCE.autoApproval`. */
export const REQUEST_ADD_INCLUDES: Readonly<Record<string, readonly string[]>> = {
  'media.create': ['requests.create'],
};

/** Core permissions each broader one includes, from the server ACL (`Permissions::from`): A includes B only when A's grants cover B's. */
export const PERMISSION_INCLUDES: Readonly<Record<string, readonly string[]>> = {
  'parties.manage': ['parties.create', 'parties.read_public'],
  ...REQUEST_ADD_INCLUDES,
};

/** Core permissions grouped by domain, in display order. */
export const PERMISSION_GROUPS: readonly { id: string; permissions: readonly string[] }[] = [
  { id: 'media', permissions: ['media.read', 'media.create', 'media.edit', 'media.delete', 'media.grab', 'queue.manage'] },
  { id: 'livetv', permissions: ['livetv.read'] },
  { id: 'requests', permissions: ['requests.create', 'requests.manage'] },
  { id: 'subtitles', permissions: ['subtitles.manage'] },
  { id: 'parties', permissions: ['parties.create', 'parties.manage', 'parties.read_public'] },
  { id: 'books', permissions: ['books.email'] },
  { id: 'admin', permissions: ['settings.access', 'users.manage', 'roles.manage'] },
];

/** True when `held` grants `perm` itself or through a broader permission that includes it; `requestAdds` is false on an older server. */
export function holdsPermission(held: readonly string[], perm: string, requestAdds = true): boolean {
  const via = (h: string) => !!PERMISSION_INCLUDES[h]?.includes(perm) && (requestAdds || !REQUEST_ADD_INCLUDES[h]?.includes(perm));
  return held.includes(perm) || held.some(via);
}

/** The held permissions that include `perm`. */
export function includedBy(held: Iterable<string>, perm: string): string[] {
  return [...held].filter((h) => PERMISSION_INCLUDES[h]?.includes(perm));
}

/** The label of a permission string, the raw string when no translation exists. */
export function scopeLabel(translate: TranslateService, scope: string): string {
  const key = `permissions.${scope}`;
  const translated = translate.instant(key);
  return translated !== key ? translated : scope;
}
