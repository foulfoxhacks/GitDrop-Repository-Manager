// SPDX-License-Identifier: Apache-2.0
import { handle } from "./relay.js";

export default {
  async fetch(request, env) {
    try {
      return await handle(request, env);
    } catch {
      return new Response(JSON.stringify({ error: "internal error" }), { status: 500, headers: { "content-type": "application/json" } });
    }
  },
};
