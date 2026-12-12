// Signing in to a tracker with one button, for every tracker the same way. Akyba on the Mac can't
// keep a secret, and ClickUp and Jira won't sign in without one, so the relay holds their secrets
// and does the two steps that need them: swapping the code for tokens, and renewing them. It
// stores nothing and logs nothing; tokens pass through on their way to the Mac.
//
// The flow:
//   1. Akyba opens /oauth/{vendor}/start with its own random state and a PKCE challenge (the
//      SHA-256 of a verifier only it knows). The relay sends the browser to the vendor's page.
//   2. The vendor sends the browser back to /oauth/{vendor}/callback with a code. The relay seals
//      the code with the challenge, so it's no use to anyone without the verifier, and hands it to
//      Akyba through an akyba:// link.
//   3. Akyba posts the sealed code and its verifier to /oauth/{vendor}/token: the relay checks the
//      verifier against the challenge and swaps the code, adding the secret where the vendor wants
//      one. /oauth/{vendor}/refresh renews tokens the same way.
// Linear takes PKCE itself and needs no secret; it goes through the same steps, so every tracker
// connects alike.
//
// Vars: LINEAR_CLIENT_ID, CLICKUP_CLIENT_ID, JIRA_CLIENT_ID. Secrets (wrangler secret put):
// OAUTH_SECRET (32 random bytes, base64), CLICKUP_CLIENT_SECRET, JIRA_CLIENT_SECRET.

const VENDORS = {
  linear: {
    authorize: 'https://linear.app/oauth/authorize',
    token: 'https://api.linear.app/oauth/token',
    client: 'LINEAR_CLIENT_ID',
    params: { response_type: 'code', scope: 'read' },
    pkce: true,
  },
  clickup: {
    authorize: 'https://app.clickup.com/api',
    token: 'https://api.clickup.com/api/v2/oauth/token',
    client: 'CLICKUP_CLIENT_ID',
    secret: 'CLICKUP_CLIENT_SECRET',
    params: {},
  },
  jira: {
    authorize: 'https://auth.atlassian.com/authorize',
    token: 'https://auth.atlassian.com/oauth/token',
    client: 'JIRA_CLIENT_ID',
    secret: 'JIRA_CLIENT_SECRET',
    params: {
      audience: 'api.atlassian.com',
      scope: 'read:jira-work read:jira-user offline_access',
      response_type: 'code',
      prompt: 'consent',
    },
  },
};

const LIMITS = {
  /** What a token or refresh request may carry. */
  bodyBytes: 4096,
  /** How long a sealed code stays good: the vendors' own codes last about as long. */
  sealedSeconds: 600,
};

/** Base64url of 16–64 bytes: what Akyba's state and challenge look like. */
const TOKEN_SHAPE = /^[A-Za-z0-9_-]{16,128}$/;

/** Answers an /oauth/… request, or `null` when the path isn't one. */
export async function oauth(request, env) {
  const url = new URL(request.url);
  const match = url.pathname.match(/^\/oauth\/([a-z]+)\/(start|callback|token|refresh)$/);
  if (!match) return null;
  const [, name, step] = match;
  const vendor = VENDORS[name];
  if (!vendor || !env[vendor.client])
    return answer(404, { error: 'not a tracker Akyba signs in to' });
  const callback = `${url.origin}/oauth/${name}/callback`;
  if (step === 'start' || step === 'callback') {
    if (request.method !== 'GET') return answer(405, { error: 'GET only' });
    return step === 'start' ? start(url, vendor, env, callback) : back(url, name, env);
  }
  if (request.method !== 'POST') return answer(405, { error: 'POST only' });
  const text = await request.text();
  if (text.length > LIMITS.bodyBytes) return answer(413, { error: 'too large' });
  let body;
  try {
    body = JSON.parse(text);
  } catch {
    return answer(400, { error: 'not JSON' });
  }
  return step === 'token'
    ? swap(body, name, vendor, env, callback)
    : renew(body, name, vendor, env);
}

/** Sends the browser to the vendor's page, with Akyba's challenge folded into the state. */
function start(url, vendor, env, callback) {
  const state = url.searchParams.get('state') ?? '';
  const challenge = url.searchParams.get('challenge') ?? '';
  if (!TOKEN_SHAPE.test(state) || !TOKEN_SHAPE.test(challenge)) {
    return answer(400, { error: 'a state and a challenge, base64url' });
  }
  const params = new URLSearchParams({
    client_id: env[vendor.client],
    redirect_uri: callback,
    state: `${state}.${challenge}`,
    ...vendor.params,
  });
  if (vendor.pkce) {
    params.set('code_challenge', challenge);
    params.set('code_challenge_method', 'S256');
  }
  return Response.redirect(`${vendor.authorize}?${params}`, 302);
}

/** The vendor's answer, sealed with the challenge, handed to Akyba. */
async function back(url, name, env) {
  const [state, challenge] = (url.searchParams.get('state') ?? '').split('.');
  if (!TOKEN_SHAPE.test(state ?? '') || !TOKEN_SHAPE.test(challenge ?? '')) {
    return answer(400, { error: 'not a sign-in Akyba started' });
  }
  const to = new URLSearchParams({ vendor: name, state });
  const code = url.searchParams.get('code');
  if (code) {
    const expires = Math.floor(Date.now() / 1000) + LIMITS.sealedSeconds;
    to.set('sealed', await seal(env, JSON.stringify({ vendor: name, code, challenge, expires })));
  } else {
    to.set('error', url.searchParams.get('error') ?? 'no code');
  }
  return new Response(null, { status: 302, headers: { location: `akyba://oauth?${to}` } });
}

/** Swaps a sealed code for tokens, once the verifier matches the challenge it was sealed with. */
async function swap(body, name, vendor, env, callback) {
  if (typeof body.sealed !== 'string' || typeof body.verifier !== 'string') {
    return answer(400, { error: 'a sealed code and a verifier' });
  }
  let opened;
  try {
    opened = JSON.parse(await open(env, body.sealed));
  } catch {
    return answer(400, { error: 'not a code this relay sealed' });
  }
  if (opened.vendor !== name) return answer(400, { error: 'sealed for another tracker' });
  if (opened.expires < Math.floor(Date.now() / 1000))
    return answer(400, { error: 'too old; sign in again' });
  if ((await challengeOf(body.verifier)) !== opened.challenge)
    return answer(400, { error: 'not your sign-in' });
  const client = env[vendor.client];
  const fields =
    name === 'linear'
      ? {
          grant_type: 'authorization_code',
          code: opened.code,
          redirect_uri: callback,
          client_id: client,
          code_verifier: body.verifier,
        }
      : name === 'clickup'
        ? { client_id: client, client_secret: env[vendor.secret], code: opened.code }
        : {
            grant_type: 'authorization_code',
            client_id: client,
            client_secret: env[vendor.secret],
            code: opened.code,
            redirect_uri: callback,
          };
  return ask(vendor, name, fields);
}

/** Renews tokens; ClickUp's never end, so there's nothing to renew. */
async function renew(body, name, vendor, env) {
  if (name === 'clickup') return answer(400, { error: "ClickUp's tokens don't expire" });
  if (typeof body.refresh_token !== 'string' || !body.refresh_token) {
    return answer(400, { error: 'a refresh token' });
  }
  const fields = {
    grant_type: 'refresh_token',
    refresh_token: body.refresh_token,
    client_id: env[vendor.client],
  };
  if (vendor.secret) fields.client_secret = env[vendor.secret];
  return ask(vendor, name, fields);
}

/** Calls the vendor's fixed token address and passes on only the tokens, never its own words. */
async function ask(vendor, name, fields) {
  const form = name === 'linear';
  const response = await fetch(vendor.token, {
    method: 'POST',
    headers: { 'content-type': form ? 'application/x-www-form-urlencoded' : 'application/json' },
    body: form ? new URLSearchParams(fields).toString() : JSON.stringify(fields),
  });
  let got = {};
  try {
    got = await response.json();
  } catch {
    // An answer that isn't JSON: said as a refusal below.
  }
  if (!response.ok || typeof got.access_token !== 'string') {
    return answer(response.status === 429 ? 429 : 400, { error: `${name} refused the sign-in` });
  }
  const tokens = { access_token: got.access_token };
  if (typeof got.refresh_token === 'string') tokens.refresh_token = got.refresh_token;
  if (typeof got.expires_in === 'number') tokens.expires_in = got.expires_in;
  return answer(200, tokens);
}

/** The PKCE challenge of a verifier: base64url of its SHA-256. */
export async function challengeOf(verifier) {
  const digest = await crypto.subtle.digest('SHA-256', new TextEncoder().encode(verifier));
  return base64url(new Uint8Array(digest));
}

async function key(env) {
  const raw = Uint8Array.from(atob(env.OAUTH_SECRET), (char) => char.charCodeAt(0));
  return crypto.subtle.importKey('raw', raw, 'AES-GCM', false, ['encrypt', 'decrypt']);
}

async function seal(env, text) {
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const sealed = await crypto.subtle.encrypt(
    { name: 'AES-GCM', iv },
    await key(env),
    new TextEncoder().encode(text),
  );
  const joined = new Uint8Array(iv.length + sealed.byteLength);
  joined.set(iv);
  joined.set(new Uint8Array(sealed), iv.length);
  return base64url(joined);
}

async function open(env, sealed) {
  const bytes = unbase64url(sealed);
  const opened = await crypto.subtle.decrypt(
    { name: 'AES-GCM', iv: bytes.slice(0, 12) },
    await key(env),
    bytes.slice(12),
  );
  return new TextDecoder().decode(opened);
}

function answer(status, body) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'content-type': 'application/json' },
  });
}

function base64url(bytes) {
  let text = '';
  for (const byte of bytes) text += String.fromCharCode(byte);
  return btoa(text).replaceAll('+', '-').replaceAll('/', '_').replace(/=+$/, '');
}

function unbase64url(text) {
  const plain = atob(text.replaceAll('-', '+').replaceAll('_', '/'));
  return Uint8Array.from(plain, (char) => char.charCodeAt(0));
}
