// This module has no model client. Its only outbound requests target OpenAI's identity service.
import { createHash, createPublicKey, randomBytes, timingSafeEqual, verify } from 'node:crypto';

const ISSUER = 'https://auth.openai.com';
const DISCOVERY = ISSUER + '/.well-known/openid-configuration';
const AUTHORIZE = ISSUER + '/api/accounts/authorize';
const TOKEN = ISSUER + '/api/accounts/oauth/token';
const RESOURCE = 'https://api.openai.com/v1';
const INITIAL = 'dynamic_agent_client';
const SCOPE = 'chatgpt.tokens.use.direct';
const secret = () => randomBytes(32).toString('base64url');
const digest = text => createHash('sha256').update(text).digest('base64url');
const present = val => typeof val === 'string' && val.trim().length > 0;
const equal = (a, b) => present(a) && present(b) &&
  timingSafeEqual(createHash('sha256').update(a).digest(), createHash('sha256').update(b).digest());

export class AuthError extends Error {
  constructor(reason) { super(reason); this.name = 'AuthError'; }
}
function requireThat(condition, reason = 'invalid') {
  if (!condition) throw new AuthError(reason);
}
export function makeFlow({ hostId, redirectUri, registration = null, reconsent = false }) {
  const target = new URL(redirectUri);
  requireThat(target.protocol === 'http:' && target.hostname === '127.0.0.1' &&
    target.port && target.pathname === '/auth/callback' && !target.search &&
    !target.hash && !target.username && !target.password);
  return { hostId, redirectUri, registration, reconsent, state: secret(), nonce: secret(),
    verifier: secret(), used: false, expires: Date.now() + 300000 };
}
export function authorizeURL(flow) {
  const u = new URL(AUTHORIZE);
  u.search = new URLSearchParams({
    client_id: flow.registration?.clientId ?? INITIAL,
    ...(flow.registration ? {} : { agent_name_hint: 'Agent Harness' }),
    ext_agent_host_id: flow.hostId,
    response_type: 'code', redirect_uri: flow.redirectUri, resource: RESOURCE,
    scope: 'openid profile email offline_access resource.invoke ' + SCOPE,
    state: flow.state, nonce: flow.nonce, code_challenge_method: 'S256',
    code_challenge: digest(flow.verifier),
    ...(flow.reconsent ? { prompt: 'consent' } : {}),
  });
  return u;
}

export function checkCallback(flow, query) {
  requireThat(!flow.used && Date.now() < flow.expires, 'expired');
  requireThat(query.getAll('state').length === 1 && equal(query.get('state'), flow.state), 'state');
  flow.used = true;
  for (const key of query.keys()) requireThat(query.getAll(key).length === 1);
  if (query.has('error')) {
    requireThat(!query.has('code'));
    throw new AuthError(query.get('error') === 'access_denied' ? 'denied' : 'provider');
  }
  const code = query.get('code');
  const clientId = query.get('client_id') ?? flow.registration?.clientId;
  requireThat(present(code) && present(clientId) && clientId !== INITIAL);
  requireThat(!flow.registration || flow.registration.clientId === clientId, 'account');
  return { code, clientId };
}

function verifyIdentity(token, jwks, flow, clientId) {
  requireThat(present(token) && token.length < 65536, 'identity');
  const parts = token.split('.');
  requireThat(parts.length === 3 && parts.every(p => /^[\w-]+$/.test(p)), 'identity');
  const decode = p => JSON.parse(Buffer.from(p, 'base64url').toString('utf8'));
  const head = decode(parts[0]);
  requireThat(head.alg === 'RS256' && present(head.kid) && !head.crit, 'identity');
  const candidates = jwks.keys.filter(k => k.kid === head.kid && k.kty === 'RSA' &&
    (!k.alg || k.alg === 'RS256') && (!k.use || k.use === 'sig'));
  requireThat(candidates.length === 1, 'identity');
  const key = createPublicKey({ key: candidates[0], format: 'jwk' });
  requireThat(verify('RSA-SHA256', Buffer.from(parts.slice(0, 2).join('.')), key,
    Buffer.from(parts[2], 'base64url')), 'identity');
  const claims = decode(parts[1]);
  const now = Math.floor(Date.now() / 1000);
  const audience = Array.isArray(claims.aud) ? claims.aud : [claims.aud];
  requireThat(claims.iss === ISSUER && audience.includes(clientId) &&
    (audience.length === 1 || claims.azp === clientId) &&
    (claims.azp === undefined || claims.azp === clientId) &&
    Number.isFinite(claims.exp) && claims.exp > now &&
    (claims.nbf === undefined || (Number.isFinite(claims.nbf) && claims.nbf <= now + 30)) &&
    (claims.iat === undefined || (Number.isFinite(claims.iat) && claims.iat <= now + 30)) &&
    present(claims.sub) && equal(claims.nonce, flow.nonce), 'identity');
  const subjectHash = digest(JSON.stringify([flow.hostId, ISSUER, clientId, claims.sub]));
  requireThat(!flow.registration || equal(flow.registration.subjectHash, subjectHash), 'account');
  return { clientId, subjectHash };
}

export async function redeem(flow, { code, clientId }, { fetchImpl = fetch } = {}) {
  requireThat(!flow.exchanged && Date.now() < flow.expires, 'expired');
  flow.exchanged = true;
  const request = async (address, data) => {
    const options = { signal: AbortSignal.timeout(10000), redirect: 'error', cache: 'no-store' };
    if (data) {
      options.method = 'POST';
      options.headers = { 'content-type': 'application/x-www-form-urlencoded' };
      options.body = new URLSearchParams(data);
    }
    return fetchImpl(address, options);
  };
  let metadata, tokens, result, failure, cleanup = 'not_issued';
  try {
    const discovery = await request(DISCOVERY);
    requireThat(discovery.ok, 'discovery');
    metadata = await discovery.json();
    requireThat(metadata.issuer === ISSUER && metadata.jwks_uri === ISSUER + '/.well-known/jwks.json'
      && metadata.token_endpoint === TOKEN && metadata.authorization_endpoint === AUTHORIZE, 'discovery');
    requireThat(Date.now() < flow.expires && !flow.cancelled, 'expired');
    const response = await request(TOKEN, { grant_type: 'authorization_code', client_id: clientId,
      code, code_verifier: flow.verifier, redirect_uri: flow.redirectUri, resource: RESOURCE });
    requireThat(response.ok, 'exchange');
    tokens = await response.json();
    const keys = await request(metadata.jwks_uri);
    requireThat(keys.ok, 'identity');
    const registration = verifyIdentity(tokens.id_token, await keys.json(), flow, clientId);
    const scopes = typeof tokens.scope === 'string' ? tokens.scope.split(/\s+/) : [];
    const granted = scopes.includes(SCOPE);
    if (granted) requireThat(present(tokens.access_token), 'exchange');
    result = { granted, registration };
  } catch (error) {
    failure = error instanceof AuthError ? error : new AuthError('network');
  } finally {
    if (present(tokens?.refresh_token)) {
      cleanup = 'unconfirmed';
      try {
        const endpoint = new URL(metadata.revocation_endpoint);
        if (endpoint.origin === ISSUER && !endpoint.username && !endpoint.password &&
            !endpoint.search && !endpoint.hash) {
          const response = await request(endpoint.href, { token: tokens.refresh_token,
            token_type_hint: 'refresh_token', client_id: clientId });
          if (response.status === 200) cleanup = 'confirmed';
        }
      } catch { /* No retries with stored tokens in this one-shot demo. */ }
    }
    tokens = null;
    flow.verifier = '';
  }
  if (failure) { failure.cleanup = cleanup; throw failure; }
  return { ...result, cleanup };
}
