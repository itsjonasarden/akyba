// Signing in to trackers through the relay, against fake vendors: where it sends the browser, what
// it hands Akyba, and what it asks each vendor. Run: node --test relay/test
import assert from 'node:assert/strict';
import { randomBytes } from 'node:crypto';
import { test } from 'node:test';

import worker from '../worker.js';
import { challengeOf } from '../oauth.js';

const env = {
  OAUTH_SECRET: randomBytes(32).toString('base64'),
  LINEAR_CLIENT_ID: 'lin-client',
  CLICKUP_CLIENT_ID: 'cu-client',
  CLICKUP_CLIENT_SECRET: 'cu-secret',
  JIRA_CLIENT_ID: 'jira-client',
  JIRA_CLIENT_SECRET: 'jira-secret',
};
const STATE = 'state-0123456789abcdef';
const VERIFIER = 'dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk';

let asked = [];
let vendorAnswer = {
  status: 200,
  body: { access_token: 'a1', refresh_token: 'r1', expires_in: 3600 },
};
globalThis.fetch = async (url, init) => {
  asked.push({ url, init });
  return new Response(JSON.stringify(vendorAnswer.body), { status: vendorAnswer.status });
};

const get = (path) => worker.fetch(new Request(`https://relay.test${path}`), env);
const post = (path, body) =>
  worker.fetch(
    new Request(`https://relay.test${path}`, { method: 'POST', body: JSON.stringify(body) }),
    env,
  );

/** Starts a sign-in and follows it back, as the browser would: the akyba:// link's parameters. */
async function signIn(vendor, code = 'code-1') {
  const challenge = await challengeOf(VERIFIER);
  const started = await get(`/oauth/${vendor}/start?state=${STATE}&challenge=${challenge}`);
  const page = new URL(started.headers.get('location'));
  const back = await get(
    `/oauth/${vendor}/callback?code=${code}&state=${page.searchParams.get('state')}`,
  );
  return { page, link: new URL(back.headers.get('location')) };
}

test('sends the browser to each vendor with its client id and the relay as the way back', async () => {
  const { page: linear } = await signIn('linear');
  assert.equal(linear.origin + linear.pathname, 'https://linear.app/oauth/authorize');
  assert.equal(linear.searchParams.get('client_id'), 'lin-client');
  assert.equal(linear.searchParams.get('redirect_uri'), 'https://relay.test/oauth/linear/callback');
  assert.equal(linear.searchParams.get('scope'), 'read');
  assert.equal(
    linear.searchParams.get('code_challenge'),
    await challengeOf(VERIFIER),
    'Linear checks PKCE itself',
  );
  assert.equal(linear.searchParams.get('code_challenge_method'), 'S256');
  const { page: jira } = await signIn('jira');
  assert.equal(jira.origin + jira.pathname, 'https://auth.atlassian.com/authorize');
  assert.equal(jira.searchParams.get('audience'), 'api.atlassian.com');
  assert.match(jira.searchParams.get('scope'), /offline_access/);
  assert.equal(
    jira.searchParams.get('code_challenge'),
    null,
    'Atlassian has no PKCE; the relay checks it',
  );
  const { page: clickup } = await signIn('clickup');
  assert.equal(clickup.origin + clickup.pathname, 'https://app.clickup.com/api');
  assert.equal(clickup.searchParams.get('client_id'), 'cu-client');
  for (const page of [linear, jira, clickup]) {
    assert.ok(!page.toString().includes('secret'), 'no secret ever goes to the browser');
  }
});

test('hands Akyba the code sealed, never in the clear', async () => {
  const { link } = await signIn('clickup', 'the-code');
  assert.equal(link.protocol, 'akyba:');
  assert.equal(link.searchParams.get('vendor'), 'clickup');
  assert.equal(link.searchParams.get('state'), STATE);
  assert.ok(!link.toString().includes('the-code'));
});

test('a refusal comes back as an error, with no code', async () => {
  const challenge = await challengeOf(VERIFIER);
  const back = await get(`/oauth/jira/callback?error=access_denied&state=${STATE}.${challenge}`);
  const link = new URL(back.headers.get('location'));
  assert.equal(link.searchParams.get('error'), 'access_denied');
  assert.equal(link.searchParams.get('sealed'), null);
});

test('swaps the code only for the verifier it was sealed with', async () => {
  const { link } = await signIn('jira');
  const sealed = link.searchParams.get('sealed');
  asked = [];
  const wrong = await post('/oauth/jira/token', { sealed, verifier: 'x'.repeat(43) });
  assert.equal(wrong.status, 400);
  assert.equal(asked.length, 0, 'Atlassian is never asked for a stranger');
  const other = await post('/oauth/clickup/token', { sealed, verifier: VERIFIER });
  assert.equal(other.status, 400, "another tracker's route won't take it");
  const forged = await post('/oauth/jira/token', {
    sealed: 'AAAA' + sealed.slice(4),
    verifier: VERIFIER,
  });
  assert.equal(forged.status, 400);
});

test('asks each vendor exactly what it wants, the secret only where it needs one', async () => {
  for (const vendor of ['linear', 'clickup', 'jira']) {
    const { link } = await signIn(vendor);
    asked = [];
    vendorAnswer = {
      status: 200,
      body: { access_token: 'a1', refresh_token: 'r1', expires_in: 3600, scope: 'x' },
    };
    const response = await post(`/oauth/${vendor}/token`, {
      sealed: link.searchParams.get('sealed'),
      verifier: VERIFIER,
    });
    assert.equal(response.status, 200, vendor);
    assert.deepEqual(await response.json(), {
      access_token: 'a1',
      refresh_token: 'r1',
      expires_in: 3600,
    });
    assert.equal(asked.length, 1);
    const { url, init } = asked[0];
    if (vendor === 'linear') {
      assert.equal(url, 'https://api.linear.app/oauth/token');
      const form = new URLSearchParams(init.body);
      assert.equal(form.get('code_verifier'), VERIFIER);
      assert.equal(form.get('client_id'), 'lin-client');
      assert.equal(form.get('client_secret'), null, 'Linear needs no secret');
      assert.equal(form.get('redirect_uri'), 'https://relay.test/oauth/linear/callback');
    } else if (vendor === 'clickup') {
      assert.equal(url, 'https://api.clickup.com/api/v2/oauth/token');
      assert.deepEqual(JSON.parse(init.body), {
        client_id: 'cu-client',
        client_secret: 'cu-secret',
        code: 'code-1',
      });
    } else {
      assert.equal(url, 'https://auth.atlassian.com/oauth/token');
      const sent = JSON.parse(init.body);
      assert.equal(sent.client_secret, 'jira-secret');
      assert.equal(sent.grant_type, 'authorization_code');
      assert.equal(sent.redirect_uri, 'https://relay.test/oauth/jira/callback');
    }
  }
});

test('renews tokens, adding the secret for Jira only; ClickUp has nothing to renew', async () => {
  asked = [];
  vendorAnswer = {
    status: 200,
    body: { access_token: 'a2', refresh_token: 'r2', expires_in: 3600 },
  };
  assert.equal((await post('/oauth/jira/refresh', { refresh_token: 'r1' })).status, 200);
  assert.equal(JSON.parse(asked[0].init.body).client_secret, 'jira-secret');
  assert.equal((await post('/oauth/linear/refresh', { refresh_token: 'r1' })).status, 200);
  assert.equal(new URLSearchParams(asked[1].init.body).get('client_secret'), null);
  assert.equal((await post('/oauth/clickup/refresh', { refresh_token: 'r1' })).status, 400);
});

test("never passes on a vendor's own words or a token it refused", async () => {
  vendorAnswer = {
    status: 400,
    body: { error: 'invalid_grant', error_description: 'refresh token r1 is revoked' },
  };
  const response = await post('/oauth/jira/refresh', { refresh_token: 'r1' });
  assert.equal(response.status, 400);
  const text = await response.text();
  assert.ok(!text.includes('r1') && !text.includes('revoked'));
});

test('only the known trackers, only the right methods, small bodies', async () => {
  assert.equal((await get('/oauth/asana/start?state=x&challenge=y')).status, 404);
  assert.equal((await post('/oauth/linear/start', {})).status, 405);
  assert.equal((await get('/oauth/linear/token')).status, 405);
  assert.equal((await get('/oauth/linear/start?state=short&challenge=y')).status, 400);
  const big = await post('/oauth/jira/refresh', { refresh_token: 'r'.repeat(5000) });
  assert.equal(big.status, 413);
});
