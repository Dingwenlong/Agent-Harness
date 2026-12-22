// Local protocol fixtures. No browser, saved registration, model call or real account.
import { after, mock, test } from 'node:test';
import assert from 'node:assert/strict';
import { createHash, generateKeyPairSync, randomUUID, sign } from 'node:crypto';
import { makeFlow, authorizeURL, checkCallback, redeem } from './oauth.mjs';

const network = mock.method(globalThis, 'fetch', async () => { throw Error('Offline test'); });
after(() => { assert.equal(network.mock.callCount(), 0); mock.restoreAll(); });

const issuer = 'https://auth.openai.com';
const resource = 'https://api.openai.com/v1';
const scopes = 'openid profile email offline_access resource.invoke chatgpt.tokens.use.direct';
const hostId = 'urn:uuid:' + randomUUID();
const redirectUri = 'http://127.0.0.1:12345/auth/callback';
const clientId = 'oaiapp_' + randomUUID().replaceAll('-', '');
const begin = (registration = null) => makeFlow({ hostId, redirectUri, registration, reconsent: false });
const params = flow => new URLSearchParams({ state: flow.state, client_id: clientId, code: 'one-use', scope: scopes });
const { privateKey, publicKey } = generateKeyPairSync('rsa', { modulusLength: 2048 });
const key = { ...publicKey.export({ format: 'jwk' }), kid: 'fixture-key', alg: 'RS256', use: 'sig' };
const metadata = {
  issuer, jwks_uri: issuer + '/.well-known/jwks.json',
  authorization_endpoint: issuer + '/api/accounts/authorize',
  token_endpoint: issuer + '/api/accounts/oauth/token',
  revocation_endpoint: issuer + '/api/accounts/oauth/revoke',
  id_token_signing_alg_values_supported: ['RS256'],
};

function simulate(flow, options = {}) {
  const now = Math.floor(Date.now() / 1000);
  const claims = { iss: issuer, sub: 'fixture-person', aud: clientId, nonce: flow.nonce,
    iat: now - 10, exp: now + 3600, ...options.claims };
  const enc = value => Buffer.from(JSON.stringify(value)).toString('base64url');
  const input = enc({ alg: key.alg, kid: key.kid, typ: 'JWT' }) + '.' + enc(claims);
  const signature = sign('RSA-SHA256', Buffer.from(input), privateKey);
  if (options.corrupt) signature[0] ^= 1;
  const tokens = { id_token: input + '.' + signature.toString('base64url'), access_token: 'sample-access',
    refresh_token: 'sample-renewable', token_type: 'Bearer', scope: scopes, expires_in: 3600, ...options.tokens };
  const calls = [];
  const fetchImpl = async (url, init) => {
    const req = new Request(url, init);
    calls.push({ url: req.url, method: req.method, body: new URLSearchParams(await req.text()) });
    if (req.url === issuer + '/.well-known/openid-configuration') return Response.json({ ...metadata, ...options.metadata });
    if (req.url === metadata.jwks_uri) return Response.json({ keys: [key] });
    if (req.url === metadata.token_endpoint) return Response.json(tokens);
    if (req.url === metadata.revocation_endpoint) return new Response(null, { status: options.revoke ?? 200 });
    throw Error('Unexpected destination');
  };
  const complete = () => {
    const query = params(flow);
    if (options.returning) query.delete('client_id');
    return redeem(flow, checkCallback(flow, query), { fetchImpl });
  };
  return { calls, complete };
}

test('dynamic registration uses a fresh nonce, state and S256 PKCE for each attempt', () => {
  const flow = begin(), other = begin();
  const url = authorizeURL(flow);
  const expected = { client_id: 'dynamic_agent_client', ext_agent_host_id: hostId,
    response_type: 'code', resource, redirect_uri: redirectUri, state: flow.state, nonce: flow.nonce,
    code_challenge_method: 'S256', code_challenge: createHash('sha256').update(flow.verifier).digest('base64url') };
  assert.equal(url.origin + url.pathname, metadata.authorization_endpoint);
  for (const [k, v] of Object.entries(expected)) assert.equal(url.searchParams.get(k), v);
  assert.ok(url.searchParams.get('agent_name_hint'));
  assert.deepEqual(new Set(url.searchParams.get('scope').split(' ')), new Set(scopes.split(' ')));
  for (const k of ['nonce', 'state', 'verifier']) assert.notEqual(flow[k], other[k]);
  assert.ok(!url.href.includes(flow.verifier));
});

test('wrong state cannot consume a pending flow, valid callback cannot be used twice', () => {
  const flow = begin(), good = params(flow), bad = params(flow);
  bad.set('state', 'mismatch');
  assert.throws(() => checkCallback(flow, bad));
  assert.deepEqual(checkCallback(flow, good), { code: 'one-use', clientId });
  assert.throws(() => checkCallback(flow, good));
});

test('declined, incomplete, ambiguous or placeholder registrations cannot proceed', () => {
  for (const change of [q => q.delete('code'), q => q.delete('client_id'),
    q => q.set('client_id', 'dynamic_agent_client'), q => q.append('code', 'second'),
    q => q.set('error', 'access_denied'), q => { q.delete('code'); q.set('error', 'access_denied'); }]) {
    const flow = begin(), q = params(flow);
    change(q);
    assert.throws(() => checkCallback(flow, q));
  }
});

test('exchange is bound to issued client, verifier and exact loopback URI; cleanup is confirmed', async () => {
  const flow = begin(), mockAuth = simulate(flow);
  const verifier = flow.verifier;
  const result = await mockAuth.complete();
  assert.equal(flow.verifier, '');
  assert.ok(result.registration.subjectHash && result.registration.subjectHash !== 'fixture-person');
  assert.deepEqual(result, { granted: true, cleanup: 'confirmed',
    registration: { clientId, subjectHash: result.registration.subjectHash } });
  const posts = mockAuth.calls.filter(c => c.method === 'POST');
  assert.deepEqual(posts.map(c => c.url), [metadata.token_endpoint, metadata.revocation_endpoint]);
  for (const [k, v] of Object.entries({ grant_type: 'authorization_code', code: 'one-use',
    client_id: clientId, code_verifier: verifier, redirect_uri: redirectUri, resource })) {
    assert.equal(posts[0].body.get(k), v);
  }
  assert.equal(posts[0].body.has('client_secret'), false);
  assert.equal(posts[1].body.get('token'), 'sample-renewable');
  assert.equal(posts[1].body.get('token_type_hint'), 'refresh_token');
  assert.equal(posts[1].body.get('client_id'), clientId);
});

test('only the exchange scope counts; missing renewable credential is not a confirmed revocation', async () => {
  const result = await simulate(begin(), { tokens: { scope: 'openid profile email', refresh_token: undefined } }).complete();
  assert.equal(result.granted, false);
  assert.equal(result.cleanup, 'not_issued');
});

test('unconfirmed remote cleanup is reported even if the scope was granted', async () => {
  const result = await simulate(begin(), { revoke: 400 }).complete();
  assert.equal(result.cleanup, 'unconfirmed');
});

test('unexpected discovery hosts cannot receive codes or renewable credentials', async () => {
  const blocked = simulate(begin(), { metadata: { token_endpoint: 'https://invalid.example/token' } });
  await assert.rejects(blocked.complete());
  assert.equal(blocked.calls.length, 1);
  const suspicious = simulate(begin(), { metadata: { revocation_endpoint: 'https://invalid.example/revoke' } });
  assert.equal((await suspicious.complete()).cleanup, 'unconfirmed');
  assert.ok(suspicious.calls.every(c => new URL(c.url).origin === issuer));
});

test('reject invalid signature, issuer, audience, nonce, expiration or missing subject', async () => {
  for (const claims of [{ iss: 'https://invalid.example' }, { aud: 'other' }, { nonce: 'other' }, { exp: 1 }, { sub: '' }]) {
    await assert.rejects(simulate(begin(), { claims }).complete());
  }
  await assert.rejects(simulate(begin(), { corrupt: true }).complete());
});

test('returning sign-in reuses registration and never substitutes a different client or account', async () => {
  const { registration } = await simulate(begin()).complete();
  const flow = begin(registration), query = authorizeURL(flow).searchParams;
  assert.equal(query.get('client_id'), clientId);
  assert.equal(query.has('agent_name_hint'), false);
  assert.deepEqual((await simulate(flow, { returning: true }).complete()).registration, registration);
  const other = begin(registration), bad = params(other);
  bad.set('client_id', 'other');
  assert.throws(() => checkCallback(other, bad));
  await assert.rejects(simulate(begin(registration), { claims: { sub: 'other' } }).complete());
});
