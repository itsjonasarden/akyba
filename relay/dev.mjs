// The relay on this Mac, in front of a fake Apple that records what it would deliver: for trying
// pushes end to end without an Apple account. Run: node relay/dev.mjs [record.jsonl]
// Relay on http://127.0.0.1:8787, fake Apple on :8788.
import { generateKeyPairSync, randomBytes } from 'node:crypto';
import { appendFileSync } from 'node:fs';
import { createServer } from 'node:http';

import worker from './worker.js';

const record = process.argv[2] ?? 'pushes.jsonl';
const { privateKey } = generateKeyPairSync('ec', { namedCurve: 'P-256' });
const env = {
  RELAY_SECRET: randomBytes(32).toString('base64'),
  APNS_KEY: privateKey.export({ type: 'pkcs8', format: 'pem' }),
  APNS_KEY_ID: 'DEVKEY',
  APNS_TEAM_ID: 'DEVTEAM',
  APNS_TOPIC: 'dev.akyba.phone',
  APNS_HOST: 'http://127.0.0.1:8788',
};

const body = (request) =>
  new Promise((done) => {
    let text = '';
    request.on('data', (chunk) => (text += chunk));
    request.on('end', () => done(text));
  });

createServer(async (request, response) => {
  const answer = await worker.fetch(
    new Request(`http://relay${request.url}`, {
      method: request.method,
      body: request.method === 'POST' ? await body(request) : undefined,
    }),
    env,
  );
  response.writeHead(answer.status, { 'content-type': 'application/json' });
  response.end(await answer.text());
}).listen(8787, '127.0.0.1');

createServer(async (request, response) => {
  appendFileSync(
    record,
    JSON.stringify({
      path: request.url,
      type: request.headers['apns-push-type'],
      topic: request.headers['apns-topic'],
      body: JSON.parse(await body(request)),
    }) + '\n',
  );
  response.writeHead(200);
  response.end('{}');
}).listen(8788, '127.0.0.1');

console.log('relay on http://127.0.0.1:8787, fake Apple on :8788, recording to', record);
