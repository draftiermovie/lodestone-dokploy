/** Session cookie set by the API (see `backend/src/auth.rs`). */
export const SESSION_COOKIE = "lodestone_session";
/** Its name before the rename to Lodestone; still accepted by the API. */
export const LEGACY_SESSION_COOKIE = "granite_session";

type CookieStore = { get(name: string): { value: string } | undefined };

/** The session token from the current cookie, or else the legacy one. */
export function sessionToken(cookies: CookieStore) {
  return (
    cookies.get(SESSION_COOKIE)?.value ??
    cookies.get(LEGACY_SESSION_COOKIE)?.value
  );
}
