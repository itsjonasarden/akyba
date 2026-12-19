// The relay against a fake Apple: what it sends, what it refuses. Run: node --test relay/test
import assert from 'node:assert/strict';
import { generateKeyPairSync, randomBytes, createVerify } from 'node:crypto';
import { test } from 'node:test';

import worker from '../worker.js';

const { privateKey, publicKey } = generateKeyPairSync('ec', { namedCurve: 'P-256' });
const env = {
  RELAY_SECRET: randomBytes(32).toString('base64'),
  APNS_KEY: privateKey.export({ type: 'pkcs8', format: 'pem' }),
  APNS_KEY_ID: 'KEY123',
  APNS_TEAM_ID: 'TEAM123',
  APNS_TOPIC: 'dev.akyba.phone',
  APNS_HOST: 'https://apple.test',
};
const TOKEN = 'ab'.repeat(32);

let sent = [];
let appleAnswer = { status: 200, body: {} };
globalThis.fetch = async (url, init) => {
  sent.push({ url, init });
  return new Response(JSON.stringify(appleAnswer.body), { status: appleAnswer.status });
};

const call = (path, body) =>
  worker.fetch(
    new Request(`https://relay.test${path}`, { method: 'POST', body: JSON.stringify(body) }),
    env,
  );

async function handleFor(kind = 'device') {
  const response = await call('/register', { token: TOKEN, environment: 'sandbox', kind });
  assert.equal(response.status, 200);
  return (await response.json()).handle;
}

test('a handle hides the token and only the relay can open it', async () => {
  const handle = await handleFor();
  assert.ok(!handle.includes(TOKEN));
  const other = await handleFor();
  assert.notEqual(handle, other, 'each registration seals afresh');
});

test('sends an alert to Apple, signed, to the token behind the handle', async () => {
  sent = [];
  appleAnswer = { status: 200, body: {} };
  const handle = await handleFor();
  const payload = {
    aps: { alert: { title: 'An agent needs you' }, 'mutable-content': 1 },
    sealed: 'xyz',
  };
  const response = await call('/push', { handle, payload });
  assert.equal(response.status, 200);
  assert.equal(sent.length, 1);
  assert.equal(sent[0].url, `https://apple.test/3/device/${TOKEN}`);
  const headers = sent[0].init.headers;
  assert.equal(headers['apns-topic'], 'dev.akyba.phone');
  assert.equal(headers['apns-push-type'], 'alert');
  assert.deepEqual(JSON.parse(sent[0].init.body), payload);
  // The JWT is ES256, signed by the key, for the team and key ids.
  const [header, claims, signature] = headers.authorization.slice('bearer '.length).split('.');
  const decode = (part) => JSON.parse(Buffer.from(part, 'base64url').toString());
  assert.deepEqual(decode(header), { alg: 'ES256', kid: 'KEY123' });
  assert.equal(decode(claims).iss, 'TEAM123');
  const verified = createVerify('SHA256')
    .update(`${header}.${claims}`)
    .verify({ key: publicKey, dsaEncoding: 'ieee-p1363' }, Buffer.from(signature, 'base64url'));
  assert.ok(verified, 'the signature checks out');
});

test("passes a pane's collapse id, so its notifications replace each other", async () => {
  sent = [];
  appleAnswer = { status: 200, body: {} };
  const handle = await handleFor();
  await call('/push', { handle, payload: { aps: {} }, collapse: '4294967297-12' });
  assert.equal(sent[0].init.headers['apns-collapse-id'], '4294967297-12');
  await call('/push', { handle, payload: { aps: {} } });
  assert.equal(sent[1].init.headers['apns-collapse-id'], undefined, 'none without one');
  await call('/push', { handle, payload: { aps: {} }, collapse: 'x'.repeat(65) });
  assert.equal(sent[2].init.headers['apns-collapse-id'], undefined, 'none past 64 bytes');
  await call('/push', { handle, payload: { aps: {} }, collapse: 42 });
  assert.equal(sent[3].init.headers['apns-collapse-id'], undefined, 'only a string');
  const activity = await handleFor('activity');
  await call('/push', { handle: activity, payload: { aps: {} }, collapse: '1-2' });
  assert.equal(sent[4].init.headers['apns-collapse-id'], undefined, 'not for a live activity');
});

test('a live activity goes to its own topic', async () => {
  sent = [];
  const handle = await handleFor('activity');
  await call('/push', {
    handle,
    payload: { aps: { event: 'update', 'content-state': {}, timestamp: 1 } },
  });
  assert.equal(sent[0].init.headers['apns-topic'], 'dev.akyba.phone.push-type.liveactivity');
  assert.equal(sent[0].init.headers['apns-push-type'], 'liveactivity');
});

test('refuses what it should', async () => {
  const handle = await handleFor();
  assert.equal((await call('/push', { handle: 'made-up', payload: {} })).status, 400);
  assert.equal(
    (await call('/register', { token: 'not hex', environment: 'sandbox', kind: 'device' })).status,
    400,
  );
  assert.equal(
    (await call('/register', { token: TOKEN, environment: 'moon', kind: 'device' })).status,
    400,
  );
  assert.equal((await call('/push', { handle, payload: { big: 'x'.repeat(5000) } })).status, 413);
  const get = await worker.fetch(new Request('https://relay.test/push'), env);
  assert.equal(get.status, 405);
});

test('tells the Mac when Apple says the phone is gone', async () => {
  appleAnswer = { status: 410, body: { reason: 'Unregistered' } };
  const handle = await handleFor();
  assert.equal((await call('/push', { handle, payload: { aps: {} } })).status, 410);
  appleAnswer = { status: 200, body: {} };
});

test('stops a flood to one handle', async () => {
  const handle = await handleFor();
  const answers = [];
  for (let i = 0; i < 35; i += 1)
    answers.push((await call('/push', { handle, payload: { aps: {} } })).status);
  assert.equal(answers.filter((status) => status === 200).length, 30);
  assert.equal(answers.at(-1), 429);
});
