import { json, response, documentResponse, viewer } from "./browser.js";

export const error = (message, status) => json({ error: message }, status);
const now = () => Math.floor(Date.now() / 1000);
const sql = (env, query, ...params) => env.DB.prepare(query).bind(...params);
const hex = (bytes) =>
  Array.from(new Uint8Array(bytes), (b) =>
    b.toString(16).padStart(2, "0"),
  ).join("");
function share(row, env) {
  return {
    id: row.id,
    publication_id: row.publication_id,
    title: row.title,
    url: env.VIEWER_ORIGIN + "/s/" + row.id,
  };
}
function limit(value, fallback) {
  const n = Number(value ?? fallback);
  if (!Number.isSafeInteger(n) || n < 1) throw new Error("Invalid limit");
  return n;
}
class InputError extends Error {
  constructor(message, status) {
    super(message);
    this.status = status;
  }
}
async function readInput(request, maxBytes) {
  if (!request.headers.get("Content-Type")?.match(/^application\/json(?:;|$)/i))
    throw new InputError("Expected a JSON document.", 415);
  const reader = request.body?.getReader();
  if (!reader) throw new InputError("Missing body.", 400);
  // JSON escaping can expand a UTF-8 byte into six ASCII characters.
  const maxWire = 6 * maxBytes + 8192;
  const decoder = new TextDecoder("utf-8", { fatal: true });
  const chunks = [];
  let total = 0;
  try {
    while (true) {
      const { done, value } = await reader.read();
      if (done) break;
      total += value.byteLength;
      if (total > maxWire) {
        await reader.cancel();
        throw new InputError("Artifact exceeds the upload limit.", 413);
      }
      chunks.push(decoder.decode(value, { stream: true }));
    }
    chunks.push(decoder.decode());
    const input = JSON.parse(chunks.join(""));
    if (
      !input ||
      !Object.hasOwn(input, "html") ||
      typeof input.html !== "string" ||
      !input.html.length ||
      typeof input.title !== "string" ||
      !input.title.trim() ||
      input.title.length > 1024 ||
      typeof input.publication_id !== "string" ||
      !input.publication_id.length ||
      input.publication_id.length > 256
    )
      throw new InputError("Expected html, title and publication_id.", 400);
    const body = new TextEncoder().encode(input.html);
    if (body.length > maxBytes)
      throw new InputError("Artifact exceeds the upload limit.", 413);
    return { body, title: input.title, publication: input.publication_id };
  } catch (e) {
    if (e instanceof InputError) throw e;
    throw new InputError("Invalid JSON document.", 400);
  } finally {
    reader.releaseLock();
  }
}
export async function create(request, env, owner) {
  if (env.CREATE_ENABLED !== "true")
    return error("Publishing is temporarily unavailable.", 503);
  const hour = Math.floor(now() / 3600);
  const [, rate] = await env.DB.batch([
    sql(env, "INSERT OR IGNORE INTO publishers(owner) VALUES (?)", owner),
    sql(
      env,
      `INSERT INTO upload_windows(owner,hour,total) SELECT owner,?,1 FROM publishers WHERE owner=? AND suspended=0
      ON CONFLICT(owner) DO UPDATE SET total=CASE WHEN hour=excluded.hour THEN total+1 ELSE 1 END, hour=excluded.hour
      WHERE hour<>excluded.hour OR total<?`,
      hour,
      owner,
      limit(env.MAX_UPLOADS_PER_HOUR, 30),
    ),
  ]);
  if (!rate.meta.changes)
    return error(
      "Publishing is restricted or the hourly request limit was reached.",
      429,
    );
  let input;
  try {
    input = await readInput(request, limit(env.MAX_ARTIFACT_BYTES, 5242880));
  } catch (e) {
    if (e instanceof InputError) return error(e.message, e.status);
    throw e;
  }
  const key = request.headers.get("Idempotency-Key") ?? input.publication;
  if (!key.length || key.length > 256)
    return error("Invalid request key.", 400);
  const digest = hex(await crypto.subtle.digest("SHA-256", input.body));
  const id = hex(crypto.getRandomValues(new Uint8Array(24)));
  // One SQLite statement serializes reservation with every other quota check.
  await sql(
    env,
    `INSERT OR IGNORE INTO shares(id,owner,request_key,publication_id,digest,title,bytes,state,created)
    SELECT ?,owner,?,?,?,?,?,'pending',? FROM publishers WHERE owner=? AND suspended=0
    AND (SELECT COALESCE(SUM(bytes),0) FROM shares WHERE owner=? AND state IN ('active','pending'))+?<=?`,
    id,
    key,
    input.publication,
    digest,
    input.title,
    input.body.length,
    now(),
    owner,
    owner,
    input.body.length,
    limit(env.MAX_PUBLISHER_BYTES, 52428800),
  ).run();
  const row = await sql(
    env,
    "SELECT * FROM shares WHERE owner=? AND request_key=?",
    owner,
    key,
  ).first();
  if (!row) return error("Publisher storage limit reached.", 413);
  if (
    row.digest !== digest ||
    row.publication_id !== input.publication ||
    row.title !== input.title
  )
    return error("The request key belongs to a different revision.", 409);
  if (row.state === "revoked")
    return error("This sharing attempt was revoked.", 410);
  if (row.state === "pending") {
    await env.ARTIFACTS.put(row.id, input.body);
    const active = await sql(
      env,
      `UPDATE shares SET state='active' WHERE id=? AND state IN ('pending','active')
      AND owner IN (SELECT owner FROM publishers WHERE suspended=0) RETURNING id`,
      row.id,
    ).first();
    if (!active) {
      await env.ARTIFACTS.delete(row.id);
      return error("This sharing attempt was revoked.", 410);
    }
  }
  return json(share(row, env), 201);
}
export async function list(env, owner) {
  const { results } = await sql(
    env,
    `SELECT id,title,publication_id FROM shares WHERE owner=? AND state='active'
    AND owner IN (SELECT owner FROM publishers WHERE suspended=0) ORDER BY created DESC,id`,
    owner,
  ).all();
  return json({ shares: results.map((row) => share(row, env)) });
}
export async function revoke(env, owner, id) {
  const row = await sql(
    env,
    "UPDATE shares SET state='revoked' WHERE owner=? AND id=? RETURNING id",
    owner,
    id,
  ).first();
  return row ? response(null, 204) : error("Link unavailable.", 404);
}
export async function read(env, id, kind, request) {
  const row = await sql(
    env,
    `SELECT id,title FROM shares JOIN publishers USING(owner)
    WHERE id=? AND state='active' AND suspended=0`,
    id,
  ).first();
  if (!row) return error("Link unavailable.", 404);
  if (kind === "viewer") return viewer(row, env);
  if (kind === "report") {
    // A no-referrer document submits its same-origin HTML form with an opaque Origin.
    const origin = request.headers.get("Origin");
    const sameOriginForm =
      origin === "null" &&
      request.headers.get("Sec-Fetch-Site") === "same-origin";
    if (origin !== env.VIEWER_ORIGIN && !sameOriginForm)
      return error("Invalid report origin.", 403);
    await sql(
      env,
      "INSERT OR IGNORE INTO reports(share_id,created) VALUES (?,?)",
      id,
      now(),
    ).run();
    return response("Report received.", 200, {
      "Content-Type": "text/plain; charset=utf-8",
    });
  }
  if (request.headers.get("Sec-Fetch-Dest") !== "iframe")
    return error("Open the shared viewer link.", 403);
  const object = await env.ARTIFACTS.get(id);
  return object
    ? documentResponse(object.body, env)
    : error("Link unavailable.", 404);
}
export async function moderate(env, id, action) {
  const row = await sql(env, "SELECT owner FROM shares WHERE id=?", id).first();
  if (!row) return error("Link unavailable.", 404);
  const mutations =
    action === "suspend"
      ? [
          sql(
            env,
            "UPDATE publishers SET suspended=1 WHERE owner=?",
            row.owner,
          ),
          sql(
            env,
            "UPDATE shares SET state='revoked' WHERE owner=?",
            row.owner,
          ),
        ]
      : [sql(env, "UPDATE shares SET state='revoked' WHERE id=?", id)];
  await env.DB.batch([
    ...mutations,
    sql(
      env,
      "INSERT INTO audit(action,share_id,created) VALUES (?,?,?)",
      action,
      id,
      now(),
    ),
    sql(env, "DELETE FROM reports WHERE share_id=?", id),
  ]);
  return response(null, 204);
}
export async function reconcile(env) {
  // Expired uploads may retry the same key until this deadline. A tombstone
  // then keeps delayed requests from recreating the link.
  await sql(
    env,
    "UPDATE shares SET state='revoked' WHERE state='pending' AND created<?",
    now() - 86400,
  ).run();
  const { results } = await sql(
    env,
    "SELECT id FROM shares WHERE state='revoked' AND cleaned=0 LIMIT 500",
  ).all();
  if (!results.length) return;
  await env.ARTIFACTS.delete(results.map((r) => r.id));
  for (let offset = 0; offset < results.length; offset += 90) {
    const ids = results.slice(offset, offset + 90).map((r) => r.id);
    await sql(
      env,
      "UPDATE shares SET cleaned=1 WHERE id IN (" +
        ids.map(() => "?").join(",") +
        ")",
      ...ids,
    ).run();
  }
}
