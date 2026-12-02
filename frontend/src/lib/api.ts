import { cacheLife, cacheTag } from "next/cache";
import { cookies } from "next/headers";
import { SESSION_COOKIE, sessionToken } from "@/lib/session";

const API_ORIGIN = process.env.API_URL ?? "http://localhost:3001";

/**
 * GET an API resource on the server with the visitor's session cookie.
 * Resolves to `null` when the session is missing, invalid, or the resource is
 * not found. Page-level guards handle sign-in redirects. Reads cookies, so
 * render callers behind <Suspense>.
 *
 * This is a private Cache Function: results are deduplicated within a request
 * and kept in the client router briefly, never in a shared server cache.
 */
export async function apiGet<T>(path: string): Promise<T | null> {
  "use cache: private";
  cacheLife("seconds");
  cacheTag(`api:${path}`);

  const token = sessionToken(await cookies());
  if (!token) return null;

  const response = await fetch(`${API_ORIGIN}${path}`, {
    headers: { Cookie: `${SESSION_COOKIE}=${token}` },
    cache: "no-store",
  });

  if (response.status === 401 || response.status === 404) {
    return null;
  }
  if (!response.ok) {
    throw new Error(`GET ${path} failed with status ${response.status}.`);
  }

  return (await response.json()) as T;
}
