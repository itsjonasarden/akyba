// Akyba's push relay: the one piece of Akyba that runs on a server. Apple delivers notifications
// and Live Activity updates only for whoever holds the app's push key, which can't ship inside
// every copy of Akyba, so Macs hand their pushes to this relay and it signs them for Apple.
//
// It never learns who anyone is. A phone registers its push token and gets back a handle: the
// token, encrypted with the relay's own secret. The phone gives the handle to the Macs it trusts;
// a Mac sends a push with the handle, and only the relay can turn it back into a token. What a
// notification says is encrypted by the Mac for the phone, so the relay and Apple can't read it.
//
// Secrets (wrangler secret put): RELAY_SECRET (32 random bytes, base64), APNS_KEY (the .p8 key's
// PEM), APNS_KEY_ID, APNS_TEAM_ID. Vars: APNS_TOPIC (the app's bundle id).

const LIMITS = {
  /** APNs refuses payloads over 4 KB; Live Activities get 4 KB too. */
  payloadBytes: 4096,
  /** The longest collapse id APNs takes. */
  collapseBytes: 64,
  /** Pushes a handle may get a minute, so a leaked handle can't flood a phone. */
  perMinute: 30,
};

const HOSTS = {
  production: 'https://api.push.apple.com',
  sandbox: 'https://api.sandbox.push.apple.com',
};

const KINDS = ['device', 'activity', 'activity-start'];

export default {
  async fetch(request, env) {
    const url = new URL(request.url);
    if (request.method !== 'POST') return answer(405, { error: 'POST only' });
    let body;
    try {
      body = await request.json();
    } catch {
      return answer(400, { error: 'not JSON' });
    }
    if (url.pathname === '/register') return register(body, env);
    if (url.pathname === '/push') return push(body, env);
    return answer(404, { error: 'no such path' });
  },
};

/** A phone's push token, for a handle it gives its Macs. */
async function register(body, env) {
  const { token, environment, kind } = body ?? {};
  if (typeof token !== 'string' || !/^[0-9a-f]{32,256}$/i.test(token)) {
    return answer(400, { error: 'token' });
  }
  if (!(environment in HOSTS)) return answer(400, { error: 'environment' });
  if (!KINDS.includes(kind)) return answer(400, { error: 'kind' });
  const handle = await seal(env, JSON.stringify({ t: token, e: environment, k: kind }));
  return answer(200, { handle });
}

/** A Mac's push for a handle, signed and sent to Apple. */
async function push(body, env) {
  const { handle, payload, priority, collapse } = body ?? {};
  if (typeof handle !== 'string' || typeof payload !== 'object' || payload === null) {
    return answer(400, { error: 'handle and payload' });
  }
  let target;
  try {
    target = JSON.parse(await open(env, handle));
  } catch {
    return answer(400, { error: 'handle' });
  }
  const json = JSON.stringify(payload);
  if (new TextEncoder().encode(json).length > LIMITS.payloadBytes) {
    return answer(413, { error: 'payload too large' });
  }
  if (!allowed(handle)) return answer(429, { error: 'too many pushes' });

  const activity = target.k !== 'device';
  const headers = {
    authorization: `bearer ${await appleToken(env)}`,
    'apns-topic': activity ? `${env.APNS_TOPIC}.push-type.liveactivity` : env.APNS_TOPIC,
    'apns-push-type': activity ? 'liveactivity' : 'alert',
    'apns-priority': priority === 'low' ? '5' : '10',
    'content-type': 'application/json',
  };
  // A notification with the same collapse id as one the phone shows replaces it: a pane's newest
  // says all its earlier ones did. Macs from before it send none.
  if (
    !activity &&
    typeof collapse === 'string' &&
    collapse.length > 0 &&
    new TextEncoder().encode(collapse).length <= LIMITS.collapseBytes
  ) {
    headers['apns-collapse-id'] = collapse;
  }
  const host = env.APNS_HOST ?? HOSTS[target.e];
  const apple = await fetch(`${host}/3/device/${target.t}`, {
    method: 'POST',
    headers,
    body: json,
  });
  if (apple.ok) return answer(200, { sent: true });
  // Gone: the app was removed or the token replaced. The Mac forgets the handle.
  if (apple.status === 410 || apple.status === 400) {
    const reason = (await apple.json().catch(() => ({}))).reason ?? 'unknown';
    if (apple.status === 410 || reason === 'BadDeviceToken') return answer(410, { error: 'gone' });
    return answer(502, { error: reason });
  }
  return answer(502, { error: `apple ${apple.status}` });
}

// MARK: Handles

async function secretKey(env) {
  const raw = Uint8Array.from(atob(env.RELAY_SECRET), (c) => c.charCodeAt(0));
  return crypto.subtle.importKey('raw', raw, 'AES-GCM', false, ['encrypt', 'decrypt']);
}

async function seal(env, text) {
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const sealed = await crypto.subtle.encrypt(
    { name: 'AES-GCM', iv },
    await secretKey(env),
    new TextEncoder().encode(text),
  );
  return base64url(new Uint8Array([...iv, ...new Uint8Array(sealed)]));
}

async function open(env, handle) {
  const bytes = unbase64url(handle);
  const opened = await crypto.subtle.decrypt(
    { name: 'AES-GCM', iv: bytes.slice(0, 12) },
    await secretKey(env),
    bytes.slice(12),
  );
  return new TextDecoder().decode(opened);
}

// MARK: Apple's token

let cached = { token: '', made: 0 };

/** The JWT Apple wants, made again every 50 minutes (Apple accepts one up to an hour old). */
async function appleToken(env) {
  const now = Math.floor(Date.now() / 1000);
  if (cached.token && now - cached.made < 50 * 60) return cached.token;
  const header = base64url(
    new TextEncoder().encode(JSON.stringify({ alg: 'ES256', kid: env.APNS_KEY_ID })),
  );
  const claims = base64url(
    new TextEncoder().encode(JSON.stringify({ iss: env.APNS_TEAM_ID, iat: now })),
  );
  const der = Uint8Array.from(
    atob(env.APNS_KEY.replace(/-----[^-]+-----/g, '').replace(/\s/g, '')),
    (c) => c.charCodeAt(0),
  );
  const key = await crypto.subtle.importKey(
    'pkcs8',
    der,
    { name: 'ECDSA', namedCurve: 'P-256' },
    false,
    ['sign'],
  );
  const signature = await crypto.subtle.sign(
    { name: 'ECDSA', hash: 'SHA-256' },
    key,
    new TextEncoder().encode(`${header}.${claims}`),
  );
  cached = { token: `${header}.${claims}.${base64url(new Uint8Array(signature))}`, made: now };
  return cached.token;
}

// MARK: Limits

const recent = new Map();

/** At most `perMinute` pushes a handle, counted in this instance; enough to stop a flood. */
function allowed(handle) {
  const now = Date.now();
  const times = (recent.get(handle) ?? []).filter((time) => now - time < 60_000);
  if (times.length >= LIMITS.perMinute) return false;
  times.push(now);
  recent.set(handle, times);
  if (recent.size > 10_000) recent.clear();
  return true;
}

// MARK: Helpers

function answer(status, body) {
  return new Response(JSON.stringify(body), {
    status,
    headers: { 'content-type': 'application/json' },
  });
}

function base64url(bytes) {
  let text = '';
  for (const byte of bytes) text += String.fromCharCode(byte);
  return btoa(text).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

function unbase64url(text) {
  const padded = text.replace(/-/g, '+').replace(/_/g, '/') + '==='.slice((text.length + 3) % 4);
  return Uint8Array.from(atob(padded), (c) => c.charCodeAt(0));
}
