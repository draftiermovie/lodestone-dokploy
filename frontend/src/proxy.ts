import { type NextRequest, NextResponse } from "next/server";

import {
  LEGACY_SESSION_COOKIE,
  SESSION_COOKIE,
  sessionToken,
} from "@/lib/session";

const API_ORIGIN = process.env.API_URL ?? "http://localhost:3001";

/**
 * Auth gate before rendering. A missing or expired session is redirected to
 * /login here, so cached page data never has to throw a redirect from inside a
 * Suspense boundary (which breaks instant-navigation validation).
 *
 * The request goes through the app's own /v0 rewrite, so it works with any
 * API_URL without exposing credentials to the browser or duplicating secrets.
 */
export async function proxy(request: NextRequest) {
  const token = sessionToken(request.cookies);
  if (!token) {
    return NextResponse.redirect(new URL("/login", request.url));
  }

  try {
    const response = await fetch(`${API_ORIGIN}/v0/auth/me`, {
      headers: { Cookie: `${SESSION_COOKIE}=${token}` },
      cache: "no-store",
    });
    if (!response.ok) {
      return NextResponse.redirect(new URL("/login", request.url));
    }
  } catch {
    // If the API is unreachable, let the page render its own error state.
  }

  const next = NextResponse.next();
  // Move a sign-in from before the rename to the new cookie name. The API
  // still decides when the session expires.
  if (!request.cookies.has(SESSION_COOKIE)) {
    next.cookies.set(SESSION_COOKIE, token, {
      httpOnly: true,
      sameSite: "lax",
      path: "/",
      secure: request.nextUrl.protocol === "https:",
      maxAge: 365 * 24 * 60 * 60,
    });
    next.cookies.delete(LEGACY_SESSION_COOKIE);
  }
  return next;
}

export const config = {
  matcher: ["/dashboard/:path*", "/settings/:path*", "/setup/:path*"],
};
