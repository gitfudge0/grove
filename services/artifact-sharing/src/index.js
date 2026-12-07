import { publisher } from "./auth.js";
import {
  create,
  list,
  read,
  revoke,
  moderate,
  reconcile,
  error,
} from "./shares.js";
import { json } from "./browser.js";

async function administrator(request, env) {
  if (!env.ADMIN_TOKEN || env.ADMIN_TOKEN.length < 32) return false;
  const value = request.headers.get("Authorization") ?? "";
  const hash = (text) =>
    crypto.subtle.digest("SHA-256", new TextEncoder().encode(text));
  const [actual, expected] = await Promise.all([
    hash(value),
    hash("Bearer " + env.ADMIN_TOKEN),
  ]);
  return crypto.subtle.timingSafeEqual(actual, expected);
}

export async function handle(request, env) {
  const url = new URL(request.url);
  const path = url.pathname;
  const method = request.method;
  if (
    ![env.VIEWER_ORIGIN, env.CONTENT_ORIGIN].every(
      (origin) =>
        new URL(origin).protocol === "https:" &&
        new URL(origin).origin === origin,
    ) ||
    env.VIEWER_ORIGIN === env.CONTENT_ORIGIN
  )
    return error("Sharing service is misconfigured.", 503);
  if (url.origin === env.CONTENT_ORIGIN) {
    const content = /^\/c\/([a-f0-9]{48})$/.exec(path);
    if (method === "GET" && content)
      return read(env, content[1], "content", request);
    return error("Link unavailable.", 404);
  }
  if (url.origin !== env.VIEWER_ORIGIN) return error("Link unavailable.", 404);
  const publicPath = /^\/s\/([a-f0-9]{48})(\/report)?$/.exec(path);
  if (publicPath) {
    if (publicPath[2] && method === "POST")
      return read(env, publicPath[1], "report", request);
    if (!publicPath[2] && method === "GET")
      return read(env, publicPath[1], "viewer", request);
  }
  if (path.startsWith("/admin/")) {
    if (!(await administrator(request, env)))
      return error("Unauthorized.", 401);
    if (method === "GET" && path === "/admin/reports") {
      const { results } = await env.DB.prepare(
        "SELECT share_id,created FROM reports ORDER BY created LIMIT 500",
      ).all();
      return json({ reports: results });
    }
    const op = /^\/admin\/(suspend|takedown)\/([a-f0-9]{48})$/.exec(path);
    if (method === "POST" && op) return moderate(env, op[2], op[1]);
  }
  if (path === "/v1/shares" || /^\/v1\/shares\/[a-f0-9]{48}$/.test(path)) {
    const owner = await publisher(request, env);
    if (!owner) return error("Sign in to manage shared artifacts.", 401);
    if (path === "/v1/shares") {
      if (method === "GET") return list(env, owner);
      if (method === "POST") return create(request, env, owner);
    } else if (method === "DELETE")
      return revoke(env, owner, path.split("/").pop());
  }
  return error("Link unavailable.", 404);
}

export default {
  async fetch(request, env) {
    try {
      return await handle(request, env);
    } catch {
      return error("Sharing service is temporarily unavailable.", 503);
    }
  },
  scheduled(_event, env, ctx) {
    ctx.waitUntil(reconcile(env));
  },
};
