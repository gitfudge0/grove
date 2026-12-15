#!/usr/bin/env bash
# Run as a normal user. Only change networking inside fresh user/network namespaces.
set -euo pipefail
if [[ ${1:-} != --isolated ]]; then
  [[ $# == 2 && -x $2 && $1 =~ ^(lan-recovery|relay-recovery|lan|lan-udp|nearby|relay|code|code-(ip6|mdns|relay|udp|tcp|both|blocked|wrong|decline|cancel|direct|work|providers|offline))$ ]] || {
    echo "Usage: $0 {lan-recovery|relay-recovery|lan|lan-udp|nearby|relay|code[-ip6|-mdns|-relay|-udp|-tcp|-both|-blocked|-wrong|-decline|-cancel|-direct|-work|-providers|-offline]} /path/to/grove-test-binary" >&2
    exit 2
  }
  mkdir -p .grove-artifacts
  exec unshare -Urn bash "$0" --isolated "$1" "$2"
fi
shift
[[ $(readlink /proc/self/ns/net) != $(readlink /proc/1/ns/net) ]] || exit 1
unset GROVE_TEST_RELAY_ENDPOINT GROVE_TEST_RELAY_CA GROVE_NETWORK_NEARBY
unset host relay h
out=$(mktemp -d "$PWD/.grove-artifacts/net-$1.XXXXXX")
export GROVE_NETWORK_QA="$out" GROVE_NETWORK_MODE="$1"
echo "$out"
bin=$2
unset WAYLAND_DISPLAY WAYLAND_SOCKET
export GROVE_ISOLATED_QA=1
ip link set lo up
unshare -n sleep 90 & client=$!
cleanup() {
  kill "$client" ${host:-} ${relay:-} ${h:-} 2>/dev/null || :
  rm -f "$out"/{key,serverkey,link,number}
}
trap cleanup EXIT
sleep .2
ip link add dev lan type veth peer name peer0
ip link set peer0 netns "$client"
ip link set lan up
ip addr add 10.52.1.1/24 brd + dev lan
peer() { nsenter -t "$client" -n "$@"; }
peer ip link set peer0 up
peer ip link set lo up
if [[ "$1" =~ ^(relay-recovery|relay|code-(relay|tcp|udp|both|direct))$ ]]; then
  unshare -n sleep 90 & host=$!
  sleep .2
  ip link add dev other type veth peer name peer1
  ip link set peer1 netns "$host"
  ip link set other up
  ip addr add 10.52.2.1/24 brd + dev other
  nsenter -t "$host" -n ip link set lo up
  nsenter -t "$host" -n ip link set peer1 up
  nsenter -t "$host" -n ip addr add 10.52.2.2/24 brd + dev peer1
  openssl req -x509 -newkey rsa:2048 -nodes -keyout "$out/key" -out "$out/ca" -subj /CN=QA -days 1 2>/dev/null
  openssl req -newkey rsa:2048 -nodes -keyout "$out/serverkey" -out "$out/csr" -subj /CN=relay 2>/dev/null
  openssl x509 -req -in "$out/csr" -CA "$out/ca" -CAkey "$out/key" -out "$out/cert" -days 1 -extfile <(echo subjectAltName=IP:10.52.1.1,IP:10.52.2.1)
  openssl x509 -in "$out/ca" -outform der -out "$out/ca.der"
  export GROVE_TEST_RELAY_CA="$out/ca.der"
  GROVE_RELAY_KEY="$out/serverkey" GROVE_RELAY_CERT="$out/cert" node relay/server.mjs >"$out/node.log" 2>&1 & relay=$!
  hostcmd=(nsenter -t "$host" -n env GROVE_TEST_RELAY_ENDPOINT=10.52.2.1:8443)
  export GROVE_TEST_RELAY_ENDPOINT=10.52.1.1:8443
  if [[ "$1" != relay-recovery && "$1" != relay && "$1" != code-relay ]]; then
    # Host on the same LAN as the controller. Filter only this disposable namespace.
    hostcmd=()
  fi
else
  hostcmd=()
fi
if [[ "$1" == code-ip6 ]]; then
  ip addr del 10.52.1.1/24 dev lan
  ip -6 addr add fe80::101/64 dev lan nodad
  peer ip -6 addr add fe80::102/64 dev peer0 nodad
else
  peer ip addr add 10.52.1.2/24 brd + dev peer0
fi
if [[ "$1" =~ ^(lan-udp|code-(mdns|udp|tcp|both|blocked|offline))$ ]]; then
  nft add table inet groveqa
  nft 'add chain inet groveqa input { type filter hook input priority 0; policy accept; }'
  if [[ "$1" != code-tcp ]]; then nft add rule inet groveqa input udp dport 47220 counter drop; fi
  if [[ "$1" == code-udp ]]; then
    # Ignore unsolicited announcements as well as browse responses.
    peer nft add table inet no_mdns
    peer nft 'add chain inet no_mdns input { type filter hook input priority 0; policy accept; }'
    peer nft add rule inet no_mdns input udp dport 5353 counter drop
  fi
  if [[ "$1" != code-mdns && "$1" != code-udp && "$1" != lan-udp ]]; then nft add rule inet groveqa input tcp dport 47219 counter drop; fi
fi
if [[ "$1" == code-offline ]]; then export GROVE_TEST_RELAY_ENDPOINT=10.52.1.1:8443; fi
if [[ "$1" == nearby ]]; then export GROVE_NETWORK_NEARBY=1; fi
if [[ "$1" == code-work || "$1" == code-providers ]]; then
  mkdir "$out/home"
  git init --quiet "$out/project"
  hostcmd=(env -i HOME="$out/home" PATH=/usr/bin SHELL=/bin/bash USER="$USER" DISPLAY="$DISPLAY"
    GROVE_NETWORK_QA="$out" GROVE_NETWORK_MODE="$1" GROVE_ISOLATED_QA=1
    GPUI_X11_SCALE_FACTOR=1 XDG_RUNTIME_DIR="$XDG_RUNTIME_DIR")
fi
args=("$bin" computers_network_qa --ignored --nocapture --test-threads=1)
timeout 60 "${hostcmd[@]}" env GROVE_NETWORK_ROLE=host GROVE_CONFIG_DIR="$out/host" GROVE_TEST_CONFIG_DIR="$out/host" "${args[@]}" >"$out/host.log" 2>&1 & h=$!
for i in {1..80}; do [[ -e "$out/link" ]] && break; sleep .1; done
if [[ "$1" == *-recovery ]]; then
  (
    for _ in {1..150}; do [[ -f "$out/ready" ]] && break; sleep .1; done
    test -f "$out/ready"
    peer nft add table inet loss
    peer nft 'add chain inet loss input { type filter hook input priority 0; policy accept; }'
    peer nft add rule inet loss input iifname peer0 counter drop
    touch "$out/dropped"
    for _ in {1..120}; do [[ -f "$out/offline" ]] && break; sleep .1; done
    peer nft list table inet loss >"$out/drop-rules"
    peer nft delete table inet loss
    touch "$out/restored"
    grep -Eq 'counter packets [1-9]' "$out/drop-rules"
  ) & fault=$!
fi
timeout 55 nsenter -t "$client" -n env GROVE_NETWORK_ROLE=client GROVE_CONFIG_DIR="$out/client" GROVE_TEST_CONFIG_DIR="$out/client" "${args[@]}" >"$out/client.log" 2>&1 || { tail -n 18 "$out/"*.log; exit 1; }
if [[ -n ${fault:-} ]]; then wait "$fault"; fi
wait "$h"
unset h
tail -n 8 "$out/"*.log
test -f "$out/done"
if [[ "$1" =~ ^(lan-udp|code-(mdns|udp|tcp|both|blocked|offline))$ ]]; then
  nft list table inet groveqa | tee "$out/firewall"
  grep -Eq 'counter packets [1-9]' "$out/firewall"
fi
if [[ "$1" =~ ^code-(blocked|wrong|decline|cancel|offline)$ ]]; then exit 0; fi
test -f "$out/client/machines.json"
test -f "$out/host/machines.json"
