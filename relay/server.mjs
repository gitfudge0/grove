// The relay matches authenticated host sockets to outbound controller sockets.
// Grove's Noise protocol supplies peer authentication and authorization inside
// the resulting byte stream. No invitation credentials are sent to this layer.
import { createPublicKey, randomBytes, verify } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { createServer as httpServer } from 'node:http';
import { createServer as tlsServer } from 'node:tls';
import { pathToFileURL } from 'node:url';

// Only temporary keys are indexed. A bucket narrows the search, never authorizes a peer.
const BEACON = /^B ([0-9]) ([A-Za-z0-9_-]{43}) ([A-Za-z0-9_-]{43}) ([A-Za-z0-9_-]{86})\n$/;
const LOOKUP = /^F ([0-9])\n$/;
const HOST = /^H ([A-Za-z0-9_-]{43}) ([A-Za-z0-9_-]{86})\n$/;
const CLIENT = /^C ([A-Za-z0-9_-]{43})\n$/;

function authentic(challenge, key, signature) {
  try {
    const publicKey = createPublicKey({
      format: 'jwk',
      key: { kty: 'OKP', crv: 'Ed25519', x: key },
    });
    return verify(null, challenge, publicKey, Buffer.from(signature, 'base64url'));
  } catch {
    return false;
  }
}

export function createRelay({ cert, key, waitMs = 60_000, idleMs = 120_000, attempts = 120 }) {
  const waiting = new Map();
  const beacons = new Map();
  const addresses = new Map();
  const stats = { waiting: 0, active: 0, paired: 0, rejected: 0, unavailable: 0, expired: 0 };
  const server = tlsServer({ cert, key, minVersion: 'TLSv1.3', handshakeTimeout: 8_000 });
  server.maxConnections = 2048;
  server.on('drop', () => stats.rejected++);
  server.on('tlsClientError', () => stats.rejected++);

  function reject(socket) {
    stats.rejected++;
    socket.destroy();
  }

  // Bound TLS work and the rate table itself. Entries expire even if the
  // remote peer never finishes its TLS handshake.
  const sweep = setInterval(() => {
    for (const [ip, entry] of addresses) {
      if (!entry.open && Date.now() >= entry.reset) addresses.delete(ip);
    }
  }, 60_000).unref();
  server.once('close', () => clearInterval(sweep));
  server.on('connection', socket => {
    const ip = socket.remoteAddress;
    if (!addresses.has(ip)) {
      if (addresses.size >= 4096) return reject(socket);
      addresses.set(ip, { count: 0, open: 0, reset: 0 });
    }
    const entry = addresses.get(ip);
    if (Date.now() >= entry.reset) {
      entry.count = 0;
      entry.reset = Date.now() + 60_000;
    }
    if (++entry.count > attempts || entry.open >= 64) return reject(socket);
    entry.open++;
    socket.once('close', () => {
      entry.open--;
      if (!entry.open && Date.now() >= entry.reset) addresses.delete(ip);
    });
  });

  function register(socket, id, beacon) {
    const queue = waiting.get(id) ?? new Map();
    if (queue.size >= 3) return reject(socket);
    waiting.set(id, queue);
    if (beacon) beacons.set(socket, beacon);
    queue.set(socket, remove);
    stats.waiting++;
    const expires = setTimeout(() => {
      stats.expired++;
      socket.destroy();
    }, waitMs);
    function remove() {
      if (!queue.delete(socket)) return;
      beacons.delete(socket);
      stats.waiting--;
      clearTimeout(expires);
      if (!queue.size) waiting.delete(id);
      socket.off('data', rejectEarlyData);
      socket.off('close', remove);
    }
    function rejectEarlyData() {
      reject(socket);
    }
    socket.once('data', rejectEarlyData);
    socket.once('close', remove);
    socket.write('R');
  }

  function connect(controller, id) {
    const queue = waiting.get(id);
    const host = queue && Array.from(queue.keys()).find(s => !s.destroyed && !s.readableEnded);
    if (!host) {
      stats.unavailable++;
      return controller.destroy();
    }
    queue.get(host)();
    stats.active++;
    stats.paired++;
    host.once('close', () => {
      stats.active--;
      controller.destroy();
    });
    controller.once('close', () => host.destroy());
    host.setTimeout(idleMs, () => host.destroy());
    controller.setTimeout(idleMs, () => controller.destroy());
    host.write('P');
    controller.write('P');
    host.pipe(controller);
    controller.pipe(host);
  }

  server.on('secureConnection', socket => {
    socket.on('error', () => socket.destroy());
    socket.setNoDelay(true);
    const challenge = randomBytes(32);
    const deadline = setTimeout(() => reject(socket), 8_000);
    socket.once('close', () => clearTimeout(deadline));
    let line = '';
    socket.on('data', function read(chunk) {
      // No pipelining before the pairing acknowledgement.
      if (line.length + chunk.length > ((line || chunk.toString('latin1'))[0] === 'B' ? 179 : 133)) return reject(socket);
      line += chunk.toString('latin1');
      if (!line.includes('\n')) return;
      socket.off('data', read);
      clearTimeout(deadline);
      const lookup = LOOKUP.exec(line);
      if (lookup) {
        const matches = [];
        for (const { bucket, pin, id } of beacons.values()) {
          if (bucket === lookup[1]) matches.push(pin + id);
          if (matches.length === 12) break;
        }
        return socket.end(Buffer.concat([Buffer.from([matches.length]), Buffer.from(matches.join(''))]));
      }
      const beacon = BEACON.exec(line);
      if (beacon) {
        const [, bucket, pin, id, signature] = beacon;
        const message = Buffer.concat([challenge, Buffer.from(bucket + pin)]);
        if (!authentic(message, id, signature)) return reject(socket);
        return register(socket, id, { bucket, pin, id });
      }
      const client = CLIENT.exec(line);
      if (client) return connect(socket, client[1]);
      const host = HOST.exec(line);
      if (!host || !authentic(challenge, host[1], host[2])) return reject(socket);
      register(socket, host[1]);
    });
    socket.write(challenge);
  });

  const health = httpServer({ requestTimeout: 5_000, headersTimeout: 5_000 }, (req, res) => {
    if (req.method !== 'GET' || req.url !== '/healthz') return res.writeHead(404).end();
    res.writeHead(server.listening ? 200 : 503, { 'Content-Type': 'application/json' });
    res.end(JSON.stringify(stats));
  });
  health.maxConnections = 16;
  return { server, health };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const { server, health } = createRelay({
    cert: readFileSync(process.env.GROVE_RELAY_CERT),
    key: readFileSync(process.env.GROVE_RELAY_KEY),
  });
  server.listen(Number(process.env.GROVE_RELAY_PORT ?? 8443), process.env.GROVE_RELAY_BIND ?? '0.0.0.0');
  health.listen(Number(process.env.GROVE_RELAY_HEALTH_PORT ?? 9090), '127.0.0.1');
}
