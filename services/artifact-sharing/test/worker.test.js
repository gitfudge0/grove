import { test } from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { build } from "esbuild";
import { Miniflare, convertV4MiniflareOptions } from "miniflare";
import { generateKeyPair, exportJWK, SignJWT } from "jose";

test("Worker validates issuer-bound access tokens and revokes links against local D1 and R2", async (t) => {
  const { privateKey, publicKey } = await generateKeyPair("RS256");
  const jwk = {
    ...(await exportJWK(publicKey)),
    alg: "RS256",
    kid: "test-key",
  };
  const viewer = "https://share.example.com",
    content = "https://content.example.net",
    issuer = "https://identity.example.org/";
  const url = viewer + "/v1/shares";
  const admin = "private-admin-test-token-".repeat(2);
  const bundle = await build({
    entryPoints: ["src/index.js"],
    platform: "browser",
    format: "esm",
    bundle: true,
    write: false,
  });
  const mf = new Miniflare(
    convertV4MiniflareOptions({
      workers: [
        {
          name: "share",
          modules: true,
          script: bundle.outputFiles[0].text,
          compatibilityDate: "2026-01-01",
          bindings: {
            VIEWER_ORIGIN: viewer,
            CONTENT_ORIGIN: content,
            OIDC_ISSUER: issuer,
            OIDC_AUDIENCE: viewer,
            OIDC_JWKS_URL: issuer + "keys",
            CREATE_ENABLED: "true",
            ADMIN_TOKEN: admin,
          },
          d1Databases: ["DB"],
          r2Buckets: ["ARTIFACTS"],
          outboundService: (request) => {
            assert.equal(request.url, issuer + "keys");
            return Response.json({ keys: [jwk] });
          },
        },
      ],
    }),
  );
  t.after(() => mf.dispose());
  const db = await mf.getD1Database("DB");
  const migration = await readFile(
    new URL("../migrations/0001_shares.sql", import.meta.url),
    "utf8",
  );
  await db.exec(migration.replace(/\s+/g, " "));
  const token = (aud) =>
    new SignJWT({})
      .setProtectedHeader({ alg: "RS256", kid: "test-key" })
      .setSubject("user")
      .setIssuer(issuer)
      .setAudience(aud)
      .setExpirationTime("5m")
      .sign(privateKey);
  const headers = {
    Authorization: "Bearer " + (await token("unused")),
    "Content-Type": "application/json",
    "Idempotency-Key": "test",
  };
  assert.equal((await mf.dispatchFetch(url, { headers })).status, 401);
  headers.Authorization = "Bearer " + (await token(viewer));
  const body = JSON.stringify({
    publication_id: "rev",
    title: "Report",
    html: "<p>Published</p>",
  });
  const created = await mf.dispatchFetch(url, {
    method: "POST",
    headers,
    body,
  });
  assert.equal(created.status, 201);
  const row = await created.json();
  assert.equal((await mf.dispatchFetch(row.url)).status, 200);
  const doc = () =>
    mf.dispatchFetch(content + "/c/" + row.id, {
      headers: { "Sec-Fetch-Dest": "iframe" },
    });
  assert.match(
    await (await doc()).text(),
    /^<p>Published<\/p>.*grove:activate-view/s,
  );
  assert.equal(
    (
      await mf.dispatchFetch(viewer + "/admin/takedown/" + row.id, {
        method: "POST",
        headers: { Authorization: "Bearer " + admin },
      })
    ).status,
    204,
  );
  assert.equal((await doc()).status, 404);
  assert.equal((await mf.dispatchFetch(row.url)).status, 404);
});
