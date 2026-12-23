// SPDX-License-Identifier: Apache-2.0
import { test } from "node:test";
import assert from "node:assert/strict";
import { handle, sign, parseRoutes, MAX_BODY, RATE_LIMIT } from "../src/relay.js";

const SECRET = "test-secret-0123456789abcdef";
const DEST = "https://hooks.example.invalid/endpoint";

function kv() {
  const m = new Map();
  return { get: async (k) => m.get(k) ?? null, put: async (k, v) => void m.set(k, v), _m: m };
}
function env(extra = {}) {
  return { RELAY_ROUTES: JSON.stringify({ team: { secret: SECRET, url: DEST } }), RELAY_KV: kv(), ...extra };
}
function mockFetch(status = 204) {
  const calls = [];
  const f = async (url, init) => {
    calls.push({ url, init });
    return new Response(null, { status });
  };
  f.calls = calls;
  return f;
}
async function signedRequest(body, { route = "team", secret = SECRET, delivery, ip = "1.2.3.4" } = {}) {
  const bytes = new TextEncoder().encode(body);
  const headers = { "content-type": "application/json", "x-gitdrop-signature-256": await sign(secret, bytes), "cf-connecting-ip": ip };
  if (delivery) headers["x-gitdrop-delivery"] = delivery;
  return new Request(`https://relay.example/v1/hooks/${route}`, { method: "POST", headers, body: bytes });
}

test("health endpoint", async () => {
  const r = await handle(new Request("https://relay.example/health"), env());
  assert.equal(r.status, 200);
});

test("forwards a valid signed request to the configured destination only", async () => {
  const f = mockFetch();
  const r = await handle(await signedRequest('{"content":"hi"}'), env(), { fetchImpl: f });
  assert.equal(r.status, 200);
  assert.equal(f.calls.length, 1);
  assert.equal(f.calls[0].url, DEST);
});

test("rejects bad signatures and unknown routes identically", async () => {
  const f = mockFetch();
  const bad = await handle(await signedRequest("{}", { secret: "wrong-secret-0123456789" }), env(), { fetchImpl: f });
  const unknown = await handle(await signedRequest("{}", { route: "nope" }), env(), { fetchImpl: f });
  assert.equal(bad.status, 401);
  assert.equal(unknown.status, 401);
  assert.deepEqual(await bad.json(), await unknown.json());
  assert.equal(f.calls.length, 0);
});

test("rejects oversized payloads", async () => {
  const f = mockFetch();
  const r = await handle(await signedRequest("x".repeat(MAX_BODY + 1)), env(), { fetchImpl: f });
  assert.equal(r.status, 413);
  assert.equal(f.calls.length, 0);
});

test("de-duplicates delivery ids", async () => {
  const f = mockFetch();
  const e = env();
  await handle(await signedRequest("{}", { delivery: "d1" }), e, { fetchImpl: f });
  const r = await handle(await signedRequest("{}", { delivery: "d1" }), e, { fetchImpl: f });
  assert.equal((await r.json()).duplicate, true);
  assert.equal(f.calls.length, 1);
});

test("rate limits per route and IP", async () => {
  const f = mockFetch();
  const e = env();
  const now = 1_700_000_000_000;
  let last;
  for (let i = 0; i <= RATE_LIMIT; i++) last = await handle(await signedRequest("{}"), e, { fetchImpl: f, now });
  assert.equal(last.status, 429);
});

test("route config ignores non-https and credentialed URLs", () => {
  const r = parseRoutes(JSON.stringify({
    a: { secret: SECRET, url: "http://insecure.example/" },
    b: { secret: SECRET, url: "https://user:pw@example.com/" },
    c: { secret: "short", url: "https://example.com/" },
    ok: { secret: SECRET, url: "https://example.com/" },
  }));
  assert.deepEqual(Object.keys(r), ["ok"]);
});

test("upstream failure maps to 502", async () => {
  const r = await handle(await signedRequest("{}"), env(), { fetchImpl: mockFetch(500) });
  assert.equal(r.status, 502);
});
