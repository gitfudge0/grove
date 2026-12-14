import assert from 'node:assert/strict';
import { execFileSync } from 'node:child_process';
import { generateKeyPairSync, randomBytes, sign } from 'node:crypto';
import { once } from 'node:events';
import { mkdtempSync, readFileSync, rmSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { after, test } from 'node:test';
import { connect } from 'node:tls';
import { createRelay } from './server.mjs';

const dir = mkdtempSync(join(tmpdir(), 'grove-relay-'));
after(() => rmSync(dir, { recursive: true, force: true }));
execFileSync('openssl', ['req', '-x509', '-newkey', 'ec', '-pkeyopt', 'ec_paramgen_curve:P-256',
  '-nodes', '-subj', '/CN=localhost', '-addext', 'subjectAltName=DNS:localhost',
  '-days', '1', '-out', 'cert', '-keyout', 'key'], { cwd: dir, stdio: 'ignore' });
const cert = readFileSync(join(dir, 'cert'));
const key = readFileSync(join(dir, 'key'));

function identity() {
  const { publicKey, privateKey } = generateKeyPairSync('ed25519');
  const id = publicKey.export({ format: 'jwk' }).x;
  return {
    id,
    header: challenge => 'H ' + id + ' ' + sign(null, challenge, privateKey).toString('base64url') + '\n',
  };
}

async function read(socket, size) {
  const chunks = [];
  while (size > 0) {
    if (socket.readableLength) {
      const chunk = socket.read(Math.min(socket.readableLength, size));
      chunks.push(chunk);
      size -= chunk.length;
    } else {
      if (socket.destroyed || socket.readableEnded) throw Error('unexpected EOF');
      await once(socket, 'readable');
    }
  }
  return Buffer.concat(chunks);
}

async function setup(t, options = {}) {
  const { server, health } = createRelay({ cert, key, ...options });
  const sockets = [];
  t.after(() => {
    for (const socket of sockets) socket.destroy();
    server.close();
    health.close();
  });
  for (const service of [server, health]) {
    service.listen(0, '127.0.0.1');
    await once(service, 'listening');
  }
  const tls = { host: '127.0.0.1', port: server.address().port, ca: cert, servername: 'localhost' };
  async function open() {
    const socket = connect(tls);
    sockets.push(socket);
    const challenge = await read(socket, 32);
    return { socket, challenge };
  }
  async function register(owner) {
    const { socket, challenge } = await open();
    const header = owner.header(challenge);
    socket.write(header.slice(0, 7));
    socket.write(header.slice(7));
    assert.equal(String(await read(socket, 1)), 'R');
    return socket;
  }
  async function join(owner) {
    const { socket } = await open();
    socket.write('C ' + owner.id + '\n');
    return socket;
  }
  async function stats() {
    const response = await fetch('http://127.0.0.1:' + health.address().port + '/healthz');
    assert.equal(response.status, 200);
    return response.json();
  }
  return { open, register, join, stats, tls };
}

function closed(socket) {
  socket.resume();
  return socket.closed ? Promise.resolve() : once(socket, 'close');
}

test('isolates keys, consumes waiting sockets FIFO and transports opaque binary data', { timeout: 5000 }, async t => {
  const { register, join, stats } = await setup(t);
  const a = identity(), b = identity();
  const first = await register(a), other = await register(b), second = await register(a);
  for (const [owner, host] of [[a, first], [a, second], [b, other]]) {
    const peer = await join(owner);
    assert.equal(String(await read(host, 1)), 'P');
    assert.equal(String(await read(peer, 1)), 'P');
    const request = randomBytes(65537);
    peer.write(request);
    assert.deepEqual(await read(host, request.length), request);
    host.write('ok');
    assert.equal(String(await read(peer, 2)), 'ok');
    peer.destroy();
    await closed(host);
  }
  await closed(await join(a));
  assert.deepEqual(await stats(), { waiting: 0, active: 0, paired: 3, rejected: 0, unavailable: 1, expired: 0 });
});

test('rejects replay, oversized headers, pipelining and malformed registrations', { timeout: 5000 }, async t => {
  const { open, stats } = await setup(t);
  const owner = identity();
  const { socket, challenge } = await open();
  const first = owner.header(challenge);
  socket.write(first);
  assert.equal(String(await read(socket, 1)), 'R');
  for (const header of [first, 'X'.repeat(134), 'C ' + owner.id + '\nextra', 'H bad\n']) {
    const peer = await open();
    peer.socket.write(header);
    await closed(peer.socket);
  }
  socket.write('early data');
  await closed(socket);
  assert.equal((await stats()).rejected, 5);
});

test('limits queues to three per key and expires unused registrations', { timeout: 5000 }, async t => {
  const { register, open, stats } = await setup(t, { waitMs: 500 });
  const owner = identity();
  const waiting = await Promise.all([register(owner), register(owner), register(owner)]);
  const extra = await open();
  extra.socket.write(owner.header(extra.challenge));
  await closed(extra.socket);
  assert.equal((await stats()).rejected, 1);
  await Promise.all(waiting.map(closed));
  assert.equal((await stats()).expired, 3);
});

test('idle pairs expire and both sockets close', { timeout: 5000 }, async t => {
  const { register, join } = await setup(t, { idleMs: 200 });
  const owner = identity();
  const host = await register(owner), peer = await join(owner);
  assert.equal(String(await read(peer, 1)), 'P');
  await Promise.all([closed(peer), closed(host)]);
});

test('bounds connection attempts per address', { timeout: 5000 }, async t => {
  const { open, tls, stats } = await setup(t, { attempts: 1 });
  await open();
  const second = connect(tls);
  await assert.rejects(once(second, 'secureConnect'));
  assert.ok((await stats()).rejected >= 1);
});

test('code lookup returns only live signed temporary registrations in the requested bucket', { timeout: 5000 }, async t => {
  const { open, join, register } = await setup(t);
  await register(identity());
  const { publicKey, privateKey } = generateKeyPairSync('ed25519');
  const id = publicKey.export({ format: 'jwk' }).x;
  const pin = randomBytes(32).toString('base64url');
  async function find(bucket) {
    const { socket } = await open();
    socket.write('F ' + bucket + '\n');
    const count = (await read(socket, 1))[0];
    return count ? String(await read(socket, 86 * count)) : '';
  }
  for (const bucket of ['2', '1']) {
    const { socket, challenge } = await open();
    const message = Buffer.concat([challenge, Buffer.from('1' + pin)]);
    socket.write('B ' + bucket + ' ' + pin + ' ' + id + ' ' + sign(null, message, privateKey).toString('base64url') + '\n');
    if (bucket === '2') await closed(socket);
    else assert.equal(String(await read(socket, 1)), 'R');
  }
  assert.equal(await find('2'), '');
  assert.equal(await find('1'), pin + id);
  const client = await join({ id });
  assert.equal(String(await read(client, 1)), 'P');
  assert.equal(await find('1'), '');
});
