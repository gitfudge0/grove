# Host public artifact links

Grove runs one sharing service for its desktop users. Publishers sign in through a browser and explicitly upload a saved HTML revision. A recipient can open the link in any supported browser and forward it to someone else. The publisher's machine can be offline. Each link opens the revision originally shared.

## What to provision

| Resource | Purpose |
| --- | --- |
| Cloudflare Worker | Receives desktop requests, serves public viewers, checks link status and runs scheduled cleanup. |
| Private R2 Standard bucket | Holds the uploaded HTML. Keep both the bucket’s custom domains and its `r2.dev` URL disabled. |
| D1 database | Stores share ownership, publication status, quotas and moderation records. |
| Two HTTPS hostnames on the Worker | The trusted origin serves the viewer and publisher API. A separate, cookie-free origin serves the sandboxed document. Reserve both names for this service. A separate registrable domain for content keeps it outside the scope of parent-domain cookies used by the viewer or identity provider. |
| Hosted OpenID Connect provider | Registers publishers and issues access tokens for the Grove sharing API. Recipients do not sign in. |

Use distinct Worker names, buckets, databases, hostnames, OAuth clients, audiences and operator credentials for staging and production. The desktop needs public service and OAuth identifiers only. [Worker custom domains](https://developers.cloudflare.com/workers/configuration/routing/custom-domains/) · [R2 bucket access](https://developers.cloudflare.com/r2/buckets/public-buckets/)

The document runs with scripts in a sandboxed frame. The content security policy limits resource loading to embedded assets, and the sandbox restricts forms, popups and top-level navigation. A script can still attempt to navigate its own frame. The content endpoint accepts browser iframe requests. Test denial on direct navigation and check the sandbox on an embedded load.

## Set up the publisher login

Create a native **public client** with authorization code and S256 PKCE. Enable public self-registration and the provider's signup throttling. Allow the desktop loopback redirect `http://127.0.0.1:{port}/callback` with a dynamically assigned port. Configure the API audience to receive RS256-signed JWT **access tokens** with an expiration, stable subject, issuer and matching audience. Verify that the provider supports the desktop’s discovery and loopback flow before distributing a configured build.

Keep the issuer URL, its published JWKS URL, the API audience and the public client ID. Use the issuer string exactly as it appears in issued tokens, including a trailing slash when present. The desktop reads `/.well-known/openid-configuration` under the issuer, sends `scope=openid` and the `audience` authorization parameter, and exchanges the code without a client secret. The token response must include a bearer access token and `expires_in`. A publisher who cancels sign-in can return to the artifact and try again.

## Configure Cloudflare

Run the following in a staging checkout first. The commands use example staging names. Choose names for your account and repeat with a separate production configuration when releasing. Enable Workers, R2 and D1 in the target Cloudflare account and ensure its zone is active for both hostnames.

```sh
cd services/artifact-sharing
npm ci
cp wrangler.example.jsonc wrangler.jsonc
npx wrangler login
npx wrangler whoami
npx wrangler r2 bucket create grove-artifacts-staging
npx wrangler d1 create grove-artifact-sharing-staging
```

Fill in `wrangler.jsonc` with the Worker name, the R2 bucket name for `ARTIFACTS`, and the D1 name and returned database ID for `DB`. Configure both hostnames as Worker custom domains. Set `VIEWER_ORIGIN` and `CONTENT_ORIGIN` to their respective HTTPS origins, with no path or trailing slash. Apply cache bypass on these hosts if your zone has rules that override the application's `no-store` responses. Set `OIDC_ISSUER`, `OIDC_AUDIENCE` and `OIDC_JWKS_URL` from the identity provider. Start with `CREATE_ENABLED` set to `"false"`. [D1 setup](https://developers.cloudflare.com/d1/get-started/) · [R2 setup](https://developers.cloudflare.com/r2/get-started/cli/)

```sh
npx wrangler d1 migrations apply grove-artifact-sharing-staging --remote
npx wrangler deploy
npx wrangler secret put ADMIN_TOKEN
```

Supply a random, environment-specific operator token of at least 32 characters at the prompt and store it in the operator secret manager. Keep host credentials, bearer links and authorization headers out of logs, analytics and support tickets. Review the account's Worker invocation logging, Logpush and reverse-proxy rules because request paths can contain bearer links. Set `CREATE_ENABLED` to `"true"` and deploy the updated Worker to enable uploads. [Worker secrets](https://developers.cloudflare.com/workers/configuration/secrets/) · [D1 migrations](https://developers.cloudflare.com/d1/reference/migrations/)

## Configure desktop releases once

After deploying the production Worker and setting up publisher login, open the Grove GitHub repository's **Settings → Secrets and variables → Actions → Variables**. Create these four **repository variables** with the production values.

| Desktop setting | Value |
| --- | --- |
| `GROVE_SHARE_ORIGIN` | The Worker's trusted viewer/API origin |
| `GROVE_SHARE_OIDC_ISSUER` | Same identity provider issuer as the Worker |
| `GROVE_SHARE_OIDC_CLIENT_ID` | Public native client ID |
| `GROVE_SHARE_OIDC_AUDIENCE` | Same API audience as the Worker |

The **Release bundles** workflow embeds these public values in every desktop installer and stops before compilation if any is missing. Users can install Grove, choose **Share**, and sign in. Recipients open the link in a browser. Keep Cloudflare credentials and `ADMIN_TOKEN` exclusively on the operator side.

When a value changes, prepare a fresh candidate and select that run in **Publish prepared release**. Publication promotes previously compiled installers. Keep the service compatible with installed versions while they still use the old values. Deploy the Worker and apply required D1 migrations when the service changes. Ordinary desktop builds reuse the running service.

For a local build, export the four settings before compiling to embed them. For a staging session, the desktop also accepts overrides from its process environment.

When sign-in fails, compare the issuer, audience, callback registration and JWKS configuration across both environments. A missing configuration message identifies the desktop setting to supply. Unlock the OS credential store if Grove cannot save the publisher session. An expired access token requires fresh sign-in.

## Operate the service

The example sets `MAX_ARTIFACT_BYTES` to 5 MiB per upload, `MAX_PUBLISHER_BYTES` to 50 MiB per publisher and `MAX_UPLOADS_PER_HOUR` to 30. Configure usage notifications for Worker requests and CPU, R2 storage and operations, D1 storage and rows read/written, and the identity provider's signup volume. Calculate the request budget for both the viewer and embedded document on every open. Track errors and latency using aggregate counts. Review usage before increasing limits. [Workers pricing](https://developers.cloudflare.com/workers/platform/pricing/) · [R2 pricing](https://developers.cloudflare.com/r2/pricing/) · [D1 pricing](https://developers.cloudflare.com/d1/platform/pricing/)

Readers can report an artifact through the trusted viewer. An operator uses an authenticated HTTP client with `Authorization: Bearer <ADMIN_TOKEN>` at the viewer origin:

| Operation | Effect |
| --- | --- |
| `GET /admin/reports` | Read the moderation queue and identify the reported share. |
| `POST /admin/takedown/{id}` | Take down the identified share. Reload the viewer and verify the previously embedded content request also fails. |
| `POST /admin/suspend/{id}` | Suspend the publisher owning that share and revoke all their shares. Pass the reported share ID. |

The example schedule runs cleanup every 15 minutes. Check scheduled cleanup outcomes and the trend in retained bytes after takedowns and revocations. To pause new uploads, set `CREATE_ENABLED` to `"false"` and deploy. Keep both hostnames and their storage bindings available so existing readers and publisher revocation keep working. Revocation prevents future loads. A reader may retain a previously downloaded copy.

## Verify before opening public uploads

1. Sign up from a fresh desktop profile. Share a saved interactive HTML artifact. Quit Grove and open the copied URL in a signed-out browser. Forward the same URL to a second signed-out browser and exercise the artifact in both.
2. Publish a later revision. Verify each link still shows its selected revision. Revoke the first link and reload both its viewer and direct document URLs. Check the second link remains usable.
3. Repeat with a live Codex conversation and a live Claude conversation. Record each provider and platform separately. Check keyboard activation, focus restoration, narrow layouts, canceled sign-in, retry after an interrupted upload, quotas and revocation after restart.
4. Use two publisher identities to verify owner-only management. Check that embedded scripts cannot access viewer credentials. Exercise the report, operator takedown and publisher suspension paths. Confirm the bucket has no public endpoint.
5. Verify a staging maintenance pause, failed upload recovery and the scheduled cleanup. Review projected costs, alert destinations and operator access before enabling production uploads. Record missing live checks in [verification guidance](verification.md).
