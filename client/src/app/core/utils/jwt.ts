/** The times of a JWT, in ms; null when it is not one this can read. */
export function jwtTimes(token: string | null | undefined): { issuedAt?: number; expiresAt?: number } | null {
  const payload = token?.split('.')[1];
  if (!payload) return null;
  try {
    const { iat, exp } = JSON.parse(atob(payload.replace(/-/g, '+').replace(/_/g, '/')));
    const ms = (s: unknown) => (typeof s === 'number' ? s * 1000 : undefined);
    return { issuedAt: ms(iat), expiresAt: ms(exp) };
  } catch {
    return null;
  }
}
