// Local one-shot demo. No external services except OpenAI's authorization endpoints.
import http from 'node:http';
import { randomBytes, randomUUID } from 'node:crypto';
import { readFileSync, mkdirSync, writeFileSync, renameSync, unlinkSync } from 'node:fs';
import { homedir } from 'node:os';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';
import { makeFlow, authorizeURL, checkCallback, redeem, AuthError } from './oauth.mjs';

const LOOP = '127.0.0.1';
const random = () => randomBytes(24).toString('hex');
const root = process.env.LOCALAPPDATA || join(homedir(), '.local', 'share');
const demoDir = join(root, 'AgentHarness', 'PlanDemo');
const asset = f => readFileSync(new URL(f, import.meta.url), 'utf8');
const page = asset('index.html');
const files = new Map([
  ['/app.css', ['text/css', asset('app.css')]],
  ['/app.js', ['text/javascript', asset('app.js')]],
  ['/chatgpt.svg', ['image/svg+xml', asset('chatgpt-logo-white.svg')]],
  ['/h.svg', ['image/svg+xml', asset('h.svg')]],
]);

function publicRegistration(dir) {
  mkdirSync(dir, { recursive: true, mode: 0o700 });
  const hostPath = join(dir, 'host.txt');
  try { writeFileSync(hostPath, 'urn:uuid:' + randomUUID(), { flag: 'wx', mode: 0o600 }); }
  catch (error) { if (error.code !== 'EEXIST') throw error; }
  const hostId = readFileSync(hostPath, 'utf8');
  if (!/^urn:uuid:[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/.test(hostId))
    throw new Error('host');
  const clientPath = join(dir, 'client.json');
  let registration = null;
  try {
    const data = JSON.parse(readFileSync(clientPath, 'utf8'));
    if (!/^[\w.-]{3,256}$/.test(data.clientId) || !/^[\w-]{43}$/.test(data.subjectHash))
      throw new Error('client');
    registration = { clientId: data.clientId, subjectHash: data.subjectHash };
  } catch (error) { if (error.code !== 'ENOENT') throw error; }
  return { hostId, registration, save({ clientId, subjectHash }) {
    if (registration) return;
    const tmp = clientPath + '.' + random();
    try {
      writeFileSync(tmp, JSON.stringify({ clientId, subjectHash }), { flag: 'wx', mode: 0o600 });
      renameSync(tmp, clientPath);
    } finally { try { unlinkSync(tmp); } catch {} }
  } };
}

function headers(res) {
  res.setHeader('Cache-Control', 'no-store');
  res.setHeader('X-Content-Type-Options', 'nosniff');
  res.setHeader('X-Frame-Options', 'DENY');
  res.setHeader('Referrer-Policy', 'strict-origin-when-cross-origin');
  res.setHeader('Content-Security-Policy',
    "default-src 'none'; style-src 'self'; script-src 'self'; img-src 'self'; connect-src 'self'; base-uri 'none'; object-src 'none'; frame-ancestors 'none'; form-action 'self' http://127.0.0.1:*/auth/callback https://auth.openai.com");
}
function reply(res, status, body = '', type = 'text/plain') {
  res.writeHead(status, { 'Content-Type': type + '; charset=utf-8' });
  res.end(body);
}
function go(res, url) {
  res.writeHead(303, { Location: url, 'Referrer-Policy': 'no-referrer' });
  res.end();
}
function listen(server, port) {
  return new Promise((yes, no) => {
    server.once('error', no);
    server.listen(port, LOOP, () => {
      server.off('error', no);
      yes(LOOP + ':' + server.address().port);
    });
  });
}
function httpServer(handle) {
  const srv = http.createServer({ requestTimeout: 15000, headersTimeout: 10000 }, (req, res) => {
    headers(res);
    Promise.resolve(handle(req, res)).catch(() => {
      if (!res.headersSent) reply(res, 500, '本机请求失败，请返回演示页重试。');
      else res.end();
    });
  });
  srv.on('clientError', (_, socket) => socket.destroy());
  return srv;
}

export async function createDemo({ port = 0, storageDir = demoDir, fetchImpl = fetch,
  flowTimeout = 300000, idleMs = 2 * 60 * 60 * 1000 } = {}) {
  const sessions = new Map();
  const cookie = 'harness_' + random().slice(0, 10);
  let pending = null, timer, host, origin;
  const isCurrent = item => pending === item && !item.flow.cancelled && Date.now() < item.flow.expires;
  function finish(item, result) {
    if (pending !== item) return;
    clearTimeout(item.timeout);
    item.flow.cancelled = true;
    item.session.result = result;
    item.listener.close();
    pending = null;
  }
  function close() {
    clearTimeout(timer);
    if (pending) finish(pending, { phase: 'cancelled' });
    sessions.clear();
    server.close();
  }
  function touch() {
    clearTimeout(timer);
    timer = setTimeout(close, idleMs);
    timer.unref();
  }
  async function start(session, action) {
    if (pending) return false;
    const ids = publicRegistration(storageDir);
    const callback = httpServer(async (req, res) => {
      res.setHeader('Referrer-Policy', 'no-referrer');
      if (req.method !== 'GET' || req.headers.host !== callbackHost ||
          req.url.split('?')[0] !== '/auth/callback') return reply(res, 404);
      if (!isCurrent(item) || item.flow.used) return reply(res, 410, '授权流程已结束。');
      const query = new URL(req.url, 'http://' + callbackHost).searchParams;
      let result;
      try {
        const grant = checkCallback(item.flow, query);
        session.result = { phase: 'checking' };
        const receipt = await redeem(item.flow, grant, { fetchImpl });
        let saved = true;
        if (isCurrent(item)) {
          try { ids.save(receipt.registration); } catch { saved = false; }
        }
        result = { phase: receipt.granted ? 'granted' : 'identity_only',
          cleanup: receipt.cleanup, saved };
      } catch (error) {
        if (error instanceof AuthError && error.message === 'state')
          return reply(res, 400, '该回调不属于本次授权。请返回原窗口。');
        result = { phase: error.message === 'denied' ? 'denied' : 'error',
          reason: error instanceof AuthError ? error.message : 'invalid',
          cleanup: error.cleanup || 'not_issued' };
      }
      if (isCurrent(item)) finish(item, result);
      go(res, origin + '/return');
    });
    // Reserve the only active flow before awaiting the ephemeral port.
    const item = { listener: callback, session, flow: {} };
    pending = item;
    let callbackHost;
    try { callbackHost = await listen(callback, 0); }
    catch (e) { if (pending === item) pending = null; throw e; }
    if (pending !== item) { callback.close(); return false; }
    item.flow = makeFlow({ ...ids, redirectUri: 'http://' + callbackHost + '/auth/callback',
      reconsent: action === 'consent' });
    item.flow.expires = Date.now() + flowTimeout;
    session.result = { phase: 'waiting', expires: item.flow.expires };
    item.timeout = setTimeout(() => finish(item, { phase: 'expired' }), flowTimeout);
    return authorizeURL(item.flow);
  }

  const server = httpServer(async (req, res) => {
    if (req.headers.host !== host) return reply(res, 403);
    const path = req.url;
    if (req.method === 'GET' && files.has(path)) {
      const [type, body] = files.get(path);
      return reply(res, 200, body, type);
    }
    const sid = (req.headers.cookie || '').split(/;\s*/).find(s => s.startsWith(cookie + '='))?.split('=')[1];
    let session = sessions.get(sid);
    if (req.method === 'GET' && (path === '/' || path === '/return')) {
      touch();
      if (!session) {
        if (sessions.size >= 48) return reply(res, 429);
        const id = random();
        session = { csrf: random(), result: { phase: 'idle' } };
        sessions.set(id, session);
        res.setHeader('Set-Cookie', cookie + '=' + id + '; Path=/; HttpOnly; SameSite=Lax');
      }
      return reply(res, 200, page.replaceAll('__CSRF__', session.csrf), 'text/html');
    }
    if (!session) return reply(res, 403);
    if (req.method === 'GET' && path === '/status') {
      if (req.headers['x-harness-ui'] !== session.csrf) return reply(res, 403);
      return reply(res, 200, JSON.stringify(session.result), 'application/json');
    }
    if (req.method !== 'POST' || req.headers.origin !== origin ||
        req.headers['content-type']?.split(';')[0] !== 'application/x-www-form-urlencoded')
      return reply(res, 403);
    let text = '';
    for await (const buf of req) {
      text += buf;
      if (text.length > 256) return reply(res, 413);
    }
    const form = new URLSearchParams(text);
    if (form.get('csrf') !== session.csrf) return reply(res, 403);
    touch();
    if (path === '/connect') {
      if (pending) return reply(res, 409, '已有授权在进行，请先返回原窗口完成或取消。');
      try {
        const url = await start(session, form.get('action'));
        if (url) return go(res, url.href);
      } catch { session.result = { phase: 'error', reason: 'startup' }; }
      return go(res, origin + '/return');
    }
    if (path === '/cancel' && pending?.session === session)
      finish(pending, { phase: 'cancelled' });
    else if (path === '/reset' && pending?.session !== session)
      session.result = { phase: 'idle' };
    else if (path === '/stop' && !pending) {
      reply(res, 200, 'ok');
      close();
      return;
    } else return reply(res, 409);
    reply(res, 200, 'ok');
  });
  host = await listen(server, port);
  origin = 'http://' + host;
  touch();
  return { origin, close };
}

if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const port = Number(process.argv[2] || 4187);
  createDemo({ port }).then(app => {
    console.log('Agent Harness · ' + app.origin);
    process.once('SIGINT', app.close);
    process.once('SIGTERM', app.close);
  }).catch(() => {
    console.error('无法启动本机演示，请确认端口空闲或指定其他端口。');
    process.exitCode = 1;
  });
}
