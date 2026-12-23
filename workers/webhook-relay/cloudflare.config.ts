// SPDX-License-Identifier: Apache-2.0
import { bindings, defineConfig } from "cf/config";

export default defineConfig({
  worker: {
    name: "gitdrop-webhook-relay",
    entrypoint: "./src/index.js",
    compatibilityDate: "2026-12-01",
    env: {
      // {"<routeId>": {"secret": "...", "url": "https://..."}} — set with `cf workers secrets update`.
      RELAY_ROUTES: bindings.secret(),
      RELAY_KV: bindings.kv(),
    },
    domains: ["gitdrop-relay.foulfoxhacks.dev"],
    observability: { enabled: true, redactQueryString: true, logs: { invocationLogs: true } },
  },
});
