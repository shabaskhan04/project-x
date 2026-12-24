# Pairing X Core and X Cortex

Pairing connects X Core (Primary, Device A) and X Cortex (Secondary, Device B)
over the private network with mutual TLS. Each device trusts one exact peer
certificate pin. There is no certificate authority and no public listener.

## 1. Network

- Use the home Wi-Fi LAN or a private Tailscale address range.
- Do not enable Tailscale Funnel or port forwarding.
- Device A has no public inbound listener. Device B listens on
  `CORTEX_ADDR` (default `0.0.0.0:9844`).
- Device A connects to Device B on that port. Device B connects to Device A
  for peer inference on `CORTEX_INFERENCE_PEER` (default port `9845`).

## 2. Create one identity per device

Run this on each device. The setup wizard also does this in Secondary mode
and never overwrites existing files.

```sh
openssl req -x509 -newkey ed25519 -nodes -subj /CN=jarvis.local \
  -addext subjectAltName=DNS:jarvis.local \
  -addext basicConstraints=critical,CA:FALSE \
  -keyout key.pem -outform DER -out node.der
openssl pkcs8 -topk8 -nocrypt -in key.pem -outform DER -out key.der
chmod 600 node.der key.der
rm -f key.pem
```

Default identity directories:

- Device A: `/data/adb/jarvis/identity` (set with `JARVIS_CORTEX_DIR`)
- Device B: `/data/adb/jarvis-cortex/state` (set with `CORTEX_IDENTITY_DIR`)

The directory must be mode 700 and both files mode 600.

## 3. Exchange the pins

Copy the public certificate only. Never copy `key.der` to the other device.

- Copy Device A `node.der` to Device B as `peer.der`.
- Copy Device B `node.der` to Device A as `peer.der`.

Both `peer.der` files must be mode 600. A missing, changed or revoked
`peer.der` makes the mutual-TLS handshake fail.

## 4. Set the addresses

On Device A (`deploy/cortex/primary.env.example`):

```
export JARVIS_CORTEX=1
export JARVIS_CORTEX_ADDR=<device-b-private-ip>:9844
export JARVIS_CORTEX_DIR=/data/adb/jarvis/identity
# optional alias: CORTEX_PEER_ADDR=<device-b-private-ip>:9844
```

On Device B (`deploy/cortex/cortex.env.example`):

```
CORTEX_ADDR=0.0.0.0:9844
CORTEX_IDENTITY_DIR=/data/adb/jarvis-cortex/state
CORTEX_INFERENCE_PEER=<device-a-private-ip>:9845
CORTEX_INFERENCE_DIR=/data/adb/jarvis-cortex/state
```

No cloud provider key goes to Device B. Device B sends agent model requests to
Device A as `inference.request` over the paired connection.

## 5. Test the connection

```sh
# On Device B
cortexd nodes pair <primary-private-ip>:9844
cortexd nodes test <cortex-private-ip>:9844

# On Device A
xcore nodes test       # gateway diagnostics for the paired Cortex
xcore nodes status     # unified device view (same as GET /v1/devices)
```

A passing result lists both devices in the dashboard Devices page.

## 6. Failure checks

Run these checks on real hardware before release use:

1. Stop Device B. Device A must keep answering from cloud or deterministic
   fallback and mark Device B offline.
2. Start Device B. The connection must recover without re-pairing.
3. Replace `peer.der` with a different certificate. Both devices must reject
   the connection.
4. Remove read permission from `key.der` or `peer.der`. The connection must
   fail closed.
5. Confirm no public address is reachable and Funnel is off.
