import test from 'node:test';
import assert from 'node:assert/strict';
import { existsSync, mkdtempSync, readdirSync, rmSync } from 'node:fs';
import { join, dirname } from 'node:path';
import { tmpdir } from 'node:os';
import { createDemo } from './server.mjs';

const request = (url, options) => fetch(url, { redirect: 'manual', ...options });
async function setup(t, options = {}) {
  const parent = tmpdir();
  const dir = mkdtempSync(join(parent, 'harness-plan-test-'));
  const app = await createDemo({ storageDir:dir, fetchImpl: () => {throw Error('unexpected network');}, ...options });
  t.after(() => {
    app.close();
    if (dirname(dir) === parent && dir.startsWith(join(parent, 'harness-plan-test-')))
      rmSync(dir, {recursive:true, force:true});
  });
  const { origin } = app;
  const page = await request(origin);
  const cookie = page.headers.get('set-cookie').split(';')[0];
  const csrf = (await page.text()).match(/name="csrf" value="(\w+)"/)[1];
  const post = (route, source = origin, marker = csrf) => request(origin + route, {
    method:'POST', headers:{ cookie, origin:source }, body:new URLSearchParams({csrf:marker}),
  });
  const status = () => request(origin + '/status', { headers:{cookie, 'x-harness-ui':csrf} }).then(r => r.json());
  const start = async () => {
    const res = await post('/connect');
    assert.equal(res.status,303);
    const url = new URL(res.headers.get('location'));
    assert.equal(url.origin, 'https://auth.openai.com');
    const cb = new URL(url.searchParams.get('redirect_uri'));
    assert.equal(cb.hostname,'127.0.0.1');
    assert.notEqual(cb.origin,origin);
    assert.equal(cb.pathname,'/auth/callback');
    cb.searchParams.set('state',url.searchParams.get('state'));
    return cb;
  };
  return {origin, status, post, start, dir};
}

test('simply opening the UI creates neither a registration nor a request to OpenAI', async t => {
  const {dir,status,origin,post} = await setup(t);
  assert.deepEqual(await status(), {phase:'idle'});
  assert.equal((await post('/connect','https://example.org')).status,403);
  assert.equal((await post('/connect',origin,'wrong')).status,403);
  assert.equal((await request(origin + '/status')).status,403);
  assert.equal((await request(origin + '/oauth.mjs')).status,403);
  assert.deepEqual(readdirSync(dir),[]);
});

test('denial does not consume a different state or disclose callback parameters', async t => {
  const {start,status,post,dir,origin} = await setup(t);
  const cb = await start();
  assert.equal((await post('/connect')).status,409);
  const wrong = new URL(cb);
  wrong.searchParams.set('state','wrong');
  assert.equal((await request(wrong)).status,400);
  assert.equal((await status()).phase,'waiting');
  cb.searchParams.set('error','access_denied');
  const denied = await request(cb);
  assert.equal(denied.headers.get('location'),origin+'/return');
  const receipt = await status();
  assert.equal(receipt.phase,'denied');
  assert.doesNotMatch(JSON.stringify(receipt),/client_id|state|verifier|code=/);
  assert.deepEqual(readdirSync(dir),['host.txt']);
  await post('/reset');
  assert.equal((await status()).phase,'idle');
});

test('cancelling while discovery is outstanding prevents code exchange and late updates', async t => {
  const entered = Promise.withResolvers();
  const resume = Promise.withResolvers();
  const calls = [];
  const {start,status,post,dir} = await setup(t, {fetchImpl:async url => {
    calls.push(url);
    entered.resolve();
    await resume.promise;
    return Response.json({issuer:'https://auth.openai.com',
      jwks_uri:'https://auth.openai.com/.well-known/jwks.json',
      authorization_endpoint:'https://auth.openai.com/api/accounts/authorize',
      token_endpoint:'https://auth.openai.com/api/accounts/oauth/token'});
  }});
  const cb = await start();
  cb.searchParams.set('client_id','oaiapp_example');
  cb.searchParams.set('code','example');
  const processing = request(cb);
  await entered.promise;
  assert.equal((await status()).phase,'checking');
  await post('/cancel');
  resume.resolve();
  await processing;
  assert.equal((await status()).phase,'cancelled');
  assert.equal(calls.length,1);
  assert.equal(existsSync(join(dir,'client.json')),false);
});

test('expired callbacks are closed and no credential is written', async t => {
  const {start,status,dir} = await setup(t,{flowTimeout:60});
  await start();
  await new Promise(r => setTimeout(r,110));
  assert.equal((await status()).phase,'expired');
  assert.deepEqual(readdirSync(dir),['host.txt']);
});
