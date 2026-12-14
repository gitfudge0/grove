# Grove relay operations

The Grove service operator owns DNS, certificates, traffic costs and incident response.
A desktop build needs a verified public endpoint for internet connections. A build
without one can still use direct networking and SSH. Users never enter relay URLs.

## Pairing code compatibility

Deploy the updated relay before enabling internet code lookup in desktop builds. The existing signed H and C routes still work. A signed B registration adds a temporary Noise public key and a public one-digit lookup bucket. F returns up to twelve waiting temporary key pairs in that bucket. Registrations leave the index on use, disconnect or timeout. Neither codes nor code verifiers belong in registration messages or logs. No directory entry can authorize access. Older relays still support invitation links.

## Deploy the service before enabling desktop builds

1. Allocate a Grove-controlled DNS name, a publicly trusted TLS certificate covering
   that name and one server reachable on TCP 443. Point all records at the same
   process. Registration queues are in memory, so round-robin replicas can strand
   peers. Use TCP pass-through preserving client addresses if a load balancer is
   required. The service speaks raw TLS 1.3. HTTP proxies cannot route it.
2. From the checkout root, run `node --test relay/server.test.mjs` with Node 24+
   and OpenSSL. Build the container with `docker build -t grove-relay relay`.
   Record the tested revision and image digest. Retain the previous digest.
3. Mount the PEM certificate chain and private key read-only from the deployment
   secret store, readable by the container's unprivileged node user. Set
   `GROVE_RELAY_CERT` and `GROVE_RELAY_KEY` to their paths inside the container.
   Map public TCP 443 to 8443, or override `GROVE_RELAY_PORT`. The listener binds
   `0.0.0.0` unless `GROVE_RELAY_BIND` is set. Keep the container filesystem
   read-only. Set resource limits and a provider traffic budget before opening
   public access. Container restart reloads renewed certificates.
4. Verify the container health check, DNS, certificate chain and TLS reachability
   from outside the hosting network. Build both QA desktops with
   `GROVE_RELAY_ENDPOINT` set to the DNS name and external port at **compile
   time**, for example `relay.example.org:443` with the actual service hostname
   substituted. Keep this value in trusted build configuration across updates.
5. On two separate internet connections, create and redeem an invitation, check
   the active internet route, exchange live workspace state and verify rejection
   of a reused invitation from a third identity. Test revocation and reconnect
   after service restart. Check direct LAN pairing during a service outage.
   Enable the endpoint in distribution builds only after these checks pass.

## Service limits and monitoring

Each TLS socket receives a random 32-byte challenge. A host registers with
`H <Ed25519 public key> <signature>\n`, signing the raw challenge and encoding
both values as unpadded base64url. The relay sends `R` to acknowledge registration.
A controller sends `C <public key>\n`. The oldest waiting socket for the same key
and the controller each receive `P`, then exchange opaque bytes with stream
backpressure. Unavailable destinations close immediately. A host registration
proves possession of the relay key. Device authorization and the single-use
credential exchange happen inside the separate end-to-end Noise connection.

At most 2,048 sockets can be open, counting two per active pair plus waiting hosts
and handshakes. One source address may open 64 concurrent sockets and make 120
attempts per minute. The process tracks up to 4,096 source addresses. Large shared
networks can hit those limits. Each host key can queue three sockets for up to 60
seconds. Idle pairs close after 120 seconds. Anyone can generate a registration
key, so apply infrastructure-level egress limits and monitor bandwidth and spend.

Inside the container, poll `GET http://127.0.0.1:9090/healthz` (override the
port with `GROVE_RELAY_HEALTH_PORT`). Alert on failed probes, capacity saturation,
a sustained rise in rejection or unavailable rates, certificate expiry and traffic
budget pressure. The response contains current `waiting` and `active` gauges and
cumulative `paired`, `rejected`, `unavailable` and `expired` counters since startup.
An idle host renewing its registration contributes to `expired`. A healthy probe
alone does not establish end-to-end reachability.

The relay can observe IP addresses, persistent relay public keys, pairings,
timing and traffic volume. It keeps queues and rate counters in memory. Avoid
logging headers, invitations or traffic at any layer. Track aggregate counters
only. No peer database or workspace storage is required on the server.

## Recovery

If pairing fails after rollout, stop desktop promotion, restore the previous
compatible container digest and certificate configuration at the same endpoint,
then repeat the two-network checks. Restarting drops active pairs and waiting
registrations. Hosts register again and clients reconnect. Check the host's
operation status before repeating any action with an uncertain outcome.
