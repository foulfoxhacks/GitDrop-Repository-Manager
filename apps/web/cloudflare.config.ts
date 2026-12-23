// SPDX-License-Identifier: Apache-2.0
// Static website: build with `npm run build`, deploy with `cf deploy ./dist`.
import { defineConfig } from "cf/config";

export default defineConfig({
  worker: {
    name: "gitdrop-web",
    compatibilityDate: "2026-12-01",
    assets: { htmlHandling: "auto-trailing-slash", notFoundHandling: "404-page" },
    domains: ["gitdrop.foulfoxhacks.dev"],
  },
});
