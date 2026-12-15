#!/usr/bin/env bash
# Linux QA only. Nothing listens on the user's network. No installed account,
# user SSH configuration or shared Grove configuration is modified.
set -euo pipefail
if [[ ${1:-} != --isolated ]]; then
  cd "$(dirname "$0")/.."
  export GROVE_QA_EXECUTABLE="$(realpath "${1:-target/debug/grove}")"
  test -x "$GROVE_QA_EXECUTABLE"
  testbin=$(cargo test --offline -p grove-server --bin grove-server --no-run --message-format=json |
    python3 -c 'import json, sys
for line in sys.stdin:
    msg=json.loads(line)
    if msg.get("executable") and msg["target"]["name"]=="grove-server":
        print(msg["executable"])')
  test -x "$testbin"
  export GROVE_OUTER_NET="$(readlink /proc/self/ns/net)"
  exec unshare --map-current-user -Un --keep-caps bash scripts/test-headless-network.sh --isolated "$testbin"
fi
[[ $(readlink /proc/self/ns/net) != "${GROVE_OUTER_NET:?}" && $EUID != 0 ]]
umask 077
out=$(mktemp -d "$HOME/.grove-network.XXXXXXXX")
export GROVE_NETWORK_FIXTURE="$out" HOME="$out/home" GROVE_CONFIG_DIR="$out/private"
export SHELL=/bin/sh GROVE_ISOLATED_QA=1
unset DISPLAY WAYLAND_DISPLAY GROVE_TEST_RELAY_ENDPOINT GROVE_TEST_RELAY_CA GROVE_LIVE_PROVIDER
mkdir "$HOME" "$GROVE_CONFIG_DIR"
git init -q "$out/project"
host() { "$GROVE_QA_EXECUTABLE" server "$@"; }
cleanup() {
  if [[ -S "$GROVE_CONFIG_DIR/runtime.sock" ]]; then host stop || :; fi
  for pid in ${server:-} ${relay:-} ${sshd:-} ${client:-}; do kill "$pid" 2>/dev/null || :; done
  wait || :
  rm -rf "$out"
}
trap cleanup EXIT
ip link set lo up
unshare -n sleep 120 & client=$!
sleep .2
peer() { nsenter -t "$client" -n "$@"; }
ip link add dev lan type veth peer name peer0
ip link set peer0 netns "$client"
ip link set lan up
ip addr add 10.52.1.1/24 dev lan
peer ip link set lo up
peer ip link set peer0 up
peer ip addr add 10.52.1.2/24 dev peer0

# Disposable forwarding-only fixture, pinned to this one isolated server.
ssh-keygen -q -t ed25519 -N '' -f "$out/host"
ssh-keygen -q -t ed25519 -N '' -f "$out/client"
echo "[10.52.1.1]:2222 $(cat "$out/host.pub")" >"$out/known"
cat >"$out/sshd_config" <<CFG
ListenAddress 10.52.1.1:2222
HostKey $out/host
PidFile $out/sshd.pid
AuthorizedKeysFile $out/client.pub
AllowUsers $(id -un)
AuthenticationMethods publickey
PasswordAuthentication no
KbdInteractiveAuthentication no
AllowTcpForwarding local
PermitOpen 127.0.0.1:47219
AllowStreamLocalForwarding no
MaxSessions 0
CFG
export GROVE_TEST_SSH_CONFIG="$out/config"
cat >"$out/config" <<CFG
Host grove-local-qa
  HostName 10.52.1.1
  Port 2222
  IdentitiesOnly yes
  IdentityAgent none
  IdentityFile $out/client
  UserKnownHostsFile $out/known
CFG
/usr/bin/sshd -D -e -f "$out/sshd_config" & sshd=$!
"$GROVE_QA_EXECUTABLE" server serve --share & server=$!
wait_ready() {
  for _ in {1..100}; do
    if [[ -S "$GROVE_CONFIG_DIR/runtime.sock" ]] && host status >/dev/null; then return; fi
    kill -0 "$server"
    sleep .05
  done
  echo "Timed out waiting for Grove" >&2
  return 1
}
wait_ready
host add "$out/project"
peer "$2" --ignored --exact network_tests::network_control --nocapture
host stop
wait "$server"
unset server

# The test CA exists only inside the disposable fixture.
openssl req -x509 -newkey rsa:2048 -nodes -keyout "$out/key" -out "$out/ca" -subj /CN=QA -days 1 2>/dev/null
openssl req -newkey rsa:2048 -nodes -keyout "$out/serverkey" -out "$out/csr" -subj /CN=network -addext subjectAltName=IP:10.52.1.1 2>/dev/null
openssl x509 -req -in "$out/csr" -CA "$out/ca" -CAkey "$out/key" -out "$out/cert" -days 1 -copy_extensions copy
openssl x509 -in "$out/ca" -outform der -out "$out/ca.der"
export GROVE_TEST_RELAY_CA="$out/ca.der" GROVE_TEST_RELAY_ENDPOINT=10.52.1.1:8443
GROVE_RELAY_KEY="$out/serverkey" GROVE_RELAY_CERT="$out/cert" node relay/server.mjs & relay=$!
rm "$out/project/marker"
"$2" --ignored --exact network_tests::relay_host --nocapture & server=$!
wait_ready
peer "$2" --ignored --exact network_tests::network_control --nocapture
host stop
wait "$server"
unset server

export GROVE_CONFIG_DIR="$out/web"
mkdir "$GROVE_CONFIG_DIR"
pin=$(openssl x509 -in "$out/cert" -pubkey -noout | openssl pkey -pubin -outform der |
  openssl dgst -sha256 -binary | openssl base64 -A)
export GROVE_TEST_WEB_PIN="$pin"
"$GROVE_QA_EXECUTABLE" server serve --web 10.52.1.1:47221 --cert "$out/cert" --key "$out/serverkey" & server=$!
wait_ready
peer timeout 60 node scripts/test-grove-web.mjs "$GROVE_QA_EXECUTABLE" --network
host stop
wait "$server"
unset server
