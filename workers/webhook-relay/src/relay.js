// SPDX-License-Identifier: Apache-2.0
// GitDrop webhook relay: accepts HMAC-signed GitDrop notifications and
// forwards them ONLY to destinations configured as Worker secrets.
//
// Security model
// - Routes come exclusively from the RELAY_ROUTES secret:
//     {"<routeId>": {"secret": "<hmac secret>", "url": "https://..."}}
//   Callers can never choose the destination URL.
// - Every request must carry X-GitDrop-Signature-256: sha256=<hex HMAC of body>.
// - Bodies over 256 KiB are rejected before verification.
// - X-GitDrop-Delivery ids are de-duplicated for 24 h in KV.
// - A fixed-window rate limit (per route + client IP) limits abuse.
// - No request bodies, secrets or URLs are logged.

export const MAX_BODY = 256 * 1024;
export const RATE_LIMIT = 60; // requests per window per route+IP
export const RATE_WINDOW_S = 60;
const DEDUPE_TTL_S = 24 * 60 * 60;
const ROUTE_RE = /^[A-Za-z0-9_-]{1,64}$/;
const DELIVERY_RE = /^[A-Za-z0-9:._-]{1,128}$/;

const json = (status, body, extra = {}) =>
  new Response(JSON.stringify(body), {
    status,
    headers: { "content-type": "application/json", "cache-control": "no-store", "x-content-type-options": "nosniff", ...extra },
  });

export function parseRoutes(raw) {
  if (!raw) return {};
  let data;
  try {
    data = JSON.parse(raw);
  } catch {
    return {};
  }
  const out = {};
  for (const [id, r] of Object.entries(data ?? {})) {
    if (!ROUTE_RE.test(id) || !r || typeof r.secret !== "string" || r.secret.length < 16 || typeof r.url !== "string") continue;
    let u;
    try {
      u = new URL(r.url);
    } catch {
      continue;
    }
    if (u.protocol !== "https:" || u.username || u.password) continue;
    out[id] = { secret: r.secret, url: u.toString() };
  }
  return out;
}

const hex = (buf) => [...new Uint8Array(buf)].map((b) => b.toString(16).padStart(2, "0")).join("");

export async function sign(secret, body) {
  const key = await crypto.subtle.importKey("raw", new TextEncoder().encode(secret), { name: "HMAC", hash: "SHA-256" }, false, ["sign"]);
  return "sha256=" + hex(await crypto.subtle.sign("HMAC", key, body));
}

function timingSafeEqual(a, b) {
  if (a.length !== b.length) return false;
  let diff = 0;
  for (let i = 0; i < a.length; i++) diff |= a.charCodeAt(i) ^ b.charCodeAt(i);
  return diff === 0;
}

async function readLimited(request) {
  const len = Number(request.headers.get("content-length") ?? "0");
  if (len > MAX_BODY) return null;
  if (!request.body) return new Uint8Array();
  const reader = request.body.getReader();
  const chunks = [];
  let total = 0;
  for (;;) {
    const { done, value } = await reader.read();
    if (done) break;
    total += value.byteLength;
    if (total > MAX_BODY) {
      await reader.cancel();
      return null;
    }
    chunks.push(value);
  }
  const out = new Uint8Array(total);
  let off = 0;
  for (const c of chunks) {
    out.set(c, off);
    off += c.byteLength;
  }
  return out;
}

async function rateLimited(env, routeId, ip, now) {
  if (!env.RELAY_KV) return false;
  const window = Math.floor(now / 1000 / RATE_WINDOW_S);
  const key = `rl:${routeId}:${ip}:${window}`;
  const count = Number((await env.RELAY_KV.get(key)) ?? "0");
  if (count >= RATE_LIMIT) return true;
  await env.RELAY_KV.put(key, String(count + 1), { expirationTtl: Math.max(60, RATE_WINDOW_S * 2) });
  return false;
}

export async function handle(request, env, { fetchImpl = fetch, now = Date.now() } = {}) {
  const url = new URL(request.url);
  if (url.pathname === "/" || url.pathname === "/health") {
    if (request.method !== "GET" && request.method !== "HEAD") return json(405, { error: "method not allowed" }, { allow: "GET, HEAD" });
    return json(200, { ok: true, service: "gitdrop-webhook-relay" });
  }
  const m = url.pathname.match(/^\/v1\/hooks\/([^/]+)$/);
  if (!m) return json(404, { error: "not found" });
  if (request.method !== "POST") return json(405, { error: "method not allowed" }, { allow: "POST" });

  const routeId = m[1];
  const routes = parseRoutes(env.RELAY_ROUTES);
  const route = ROUTE_RE.test(routeId) ? routes[routeId] : undefined;
  // Same response for unknown routes and bad signatures: do not reveal which routes exist.
  const unauthorized = () => json(401, { error: "invalid signature" });

  const ip = request.headers.get("cf-connecting-ip") ?? "unknown";
  if (await rateLimited(env, routeId, ip, now)) return json(429, { error: "rate limited" }, { "retry-after": String(RATE_WINDOW_S) });

  const body = await readLimited(request);
  if (body === null) return json(413, { error: "payload too large" });

  const sig = request.headers.get("x-gitdrop-signature-256") ?? "";
  if (!route || !/^sha256=[0-9a-f]{64}$/.test(sig)) return unauthorized();
  const expected = await sign(route.secret, body);
  if (!timingSafeEqual(expected, sig)) return unauthorized();

  const delivery = request.headers.get("x-gitdrop-delivery");
  if (delivery !== null && !DELIVERY_RE.test(delivery)) return json(400, { error: "invalid delivery id" });
  if (delivery && env.RELAY_KV) {
    const dk = `dd:${routeId}:${delivery}`;
    if (await env.RELAY_KV.get(dk)) return json(200, { ok: true, duplicate: true });
    await env.RELAY_KV.put(dk, "1", { expirationTtl: DEDUPE_TTL_S });
  }

  let upstream;
  try {
    upstream = await fetchImpl(route.url, {
      method: "POST",
      headers: { "content-type": request.headers.get("content-type") ?? "application/json", "user-agent": "GitDrop-Relay/1" },
      body,
      redirect: "manual",
      signal: AbortSignal.timeout(10_000),
    });
  } catch {
    return json(502, { error: "upstream unreachable" });
  }
  const ok = upstream.status >= 200 && upstream.status < 300;
  return json(ok ? 200 : 502, { ok, upstreamStatus: upstream.status }, upstream.status === 429 && upstream.headers.get("retry-after") ? { "retry-after": upstream.headers.get("retry-after") } : {});
}
