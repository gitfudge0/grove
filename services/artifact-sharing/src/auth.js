import { createRemoteJWKSet, jwtVerify } from "jose";

const keysets = new Map();
export async function publisher(request, env) {
  const token = request.headers
    .get("Authorization")
    ?.match(/^Bearer ([^ ]+)$/)?.[1];
  if (!token) return null;
  const url = new URL(env.OIDC_JWKS_URL);
  if (url.protocol !== "https:")
    throw new Error("Invalid identity configuration");
  if (!keysets.has(url.href)) keysets.set(url.href, createRemoteJWKSet(url));
  try {
    const { payload } = await jwtVerify(token, keysets.get(url.href), {
      issuer: env.OIDC_ISSUER,
      audience: env.OIDC_AUDIENCE,
      algorithms: ["RS256"],
      requiredClaims: ["sub", "exp"],
    });
    return typeof payload.sub === "string" && payload.sub.length > 0
      ? JSON.stringify([payload.iss, payload.sub])
      : null;
  } catch {
    return null;
  }
}
