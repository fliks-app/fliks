/** A page of a video player: the account's, or a share's. */
export const isPlayerUrl = (url: string): boolean => /^\/(share\/)?watch/.test(url);

/** A share page a visitor opens without an account; `/share/with-me` needs one. */
export const isPublicShareUrl = (url: string): boolean => /^\/share(\/(watch|read)\/|[?#]|$)/.test(url);

/** Any share page, `/share/with-me` included. */
export const isShareUrl = (url: string): boolean => /^\/share([/?#]|$)/.test(url);

/** Where to go when there is nowhere to go back to: a visitor has no home but the share. */
export const homeOf = (url: string): string => (isPublicShareUrl(url) ? '/share' : '/');
