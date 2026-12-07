import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { DatabaseSync } from "node:sqlite";
import {
  create,
  list,
  read,
  revoke,
  moderate,
  reconcile,
} from "../src/shares.js";
import { handle } from "../src/index.js";

function setup() {
  const db = new DatabaseSync(":memory:");
  db.exec(
    readFileSync(
      new URL("../migrations/0001_shares.sql", import.meta.url),
      "utf8",
    ),
  );
  const bucket = new Map();
  function statement(text, params = []) {
    const s = db.prepare(text);
    return {
      bind: (...values) => statement(text, values),
      run: () => ({ meta: s.run(...params) }),
      first: () => s.get(...params),
      all: () => ({ results: s.all(...params) }),
    };
  }
  return {
    VIEWER_ORIGIN: "https://view.example",
    CONTENT_ORIGIN: "https://artifact.example",
    CREATE_ENABLED: "true",
    OIDC_JWKS_URL: "https://identity.example/keys",
    DB: {
      prepare: statement,
      batch: (qs) => {
        db.exec("BEGIN");
        try {
          const result = qs.map((q) => q.run());
          db.exec("COMMIT");
          return result;
        } catch (e) {
          db.exec("ROLLBACK");
          throw e;
        }
      },
    },
    ARTIFACTS: {
      put: (id, bytes) => bucket.set(id, { body: bytes }),
      get: (id) => bucket.get(id),
      delete: (ids) => [ids].flat().forEach((id) => bucket.delete(id)),
    },
    db,
    bucket,
  };
}
function upload(
  env,
  owner = "one",
  key = "attempt",
  html = "<button>ok</button>",
) {
  return create(
    new Request(env.VIEWER_ORIGIN + "/v1/shares", {
      method: "POST",
      headers: { "Content-Type": "application/json", "Idempotency-Key": key },
      body: JSON.stringify({ publication_id: "rev1", title: "<unsafe>", html }),
    }),
    env,
    owner,
  );
}
test("concurrent retries converge and revoked attempts cannot resurrect", async () => {
  const env = setup();
  const [a, b] = await Promise.all([upload(env), upload(env)]);
  const first = await a.json();
  assert.equal(a.status, 201);
  assert.deepEqual(await b.json(), first);
  assert.equal(env.bucket.size, 1);
  assert.equal((await upload(env, "one", "attempt", "different")).status, 409);
  assert.equal((await revoke(env, "other", first.id)).status, 404);
  assert.equal((await revoke(env, "one", first.id)).status, 204);
  assert.equal((await upload(env)).status, 410);
  const next = await (await upload(env, "one", "another")).json();
  assert.notEqual(first.id, next.id);
  assert.deepEqual((await (await list(env, "one")).json()).shares, [next]);
  await reconcile(env);
  assert.equal(env.bucket.size, 1);
});
test("failed object upload can resume and quotas account for reservations", async () => {
  const env = setup();
  env.MAX_PUBLISHER_BYTES = "19";
  const put = env.ARTIFACTS.put;
  env.ARTIFACTS.put = () => {
    throw new Error("R2 unavailable");
  };
  await assert.rejects(upload(env));
  assert.deepEqual((await (await list(env, "one")).json()).shares, []);
  env.ARTIFACTS.put = put;
  assert.equal((await upload(env, "one", "other")).status, 413);
  assert.equal((await upload(env)).status, 201);
  env.CREATE_ENABLED = "false";
  assert.equal((await upload(env)).status, 503);
});
test("signed-out viewer, isolated content, abuse report and publisher suspension", async () => {
  const env = setup();
  const { id, url } = await (await upload(env)).json();
  const view = await handle(new Request(url), env);
  assert.equal(view.headers.get("Cache-Control"), "no-store");
  assert.match(await view.text(), /sandbox="allow-scripts"/);
  const document = env.CONTENT_ORIGIN + "/c/" + id;
  assert.equal((await handle(new Request(document), env)).status, 403);
  const frame = new Request(document, {
    headers: { "Sec-Fetch-Dest": "iframe" },
  });
  const embedded = await handle(frame, env);
  assert.equal(embedded.status, 200);
  assert.match(
    embedded.headers.get("Content-Security-Policy"),
    /sandbox allow-scripts;/,
  );
  assert.match(
    await embedded.text(),
    /^<button>ok<\/button>.*grove:activate-view/s,
  );
  assert.equal(
    (
      await handle(
        new Request(url + "/report", {
          method: "POST",
          headers: { Origin: "null", "Sec-Fetch-Site": "same-origin" },
        }),
        env,
      )
    ).status,
    200,
  );
  assert.equal(env.db.prepare("SELECT COUNT(*) AS n FROM reports").get().n, 1);
  await moderate(env, id, "suspend");
  assert.equal((await handle(new Request(url), env)).status, 404);
  assert.equal((await handle(frame, env)).status, 404);
  assert.equal((await upload(env, "one", "retry")).status, 429);
  assert.equal((await upload(env, "two")).status, 201);
  assert.equal(
    (await handle(new Request(env.VIEWER_ORIGIN + "/v1/shares"), env)).status,
    401,
  );
});
