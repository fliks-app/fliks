/** A page of a video player: the account's, or a share's. */
export const isPlayerUrl = (url: string): boolean => /^\/(share\/)?watch/.test(url);

/** A share page a visitor opens without an account; `/share/with-me` needs one. */
export const isPublicShareUrl = (url: string): boolean => /^\/share(\/(watch|read)\/|[?#]|$)/.test(url);
