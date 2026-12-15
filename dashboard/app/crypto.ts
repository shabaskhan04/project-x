import { argon2idAsync } from "@noble/hashes/argon2.js";
import { xchacha20poly1305 } from "@noble/ciphers/chacha.js";
import { bytesToHex, hexToBytes, concatBytes } from "@noble/hashes/utils.js";
const bytes = (s: string) => new TextEncoder().encode(s);
export function derive(pass: string, device: string) {
  return argon2idAsync(bytes(pass), bytes("dashboard/v1/" + device), {
    m: 32768,
    t: 3,
    p: 1,
    dkLen: 32,
  });
}
export function seal(key: Uint8Array, context: string, value: string) {
  const nonce = crypto.getRandomValues(new Uint8Array(24));
  return bytesToHex(
    concatBytes(
      nonce,
      xchacha20poly1305(key, nonce, bytes(context)).encrypt(bytes(value)),
    ),
  );
}
export function openBox(key: Uint8Array, context: string, box: string) {
  const data = hexToBytes(box);
  return new TextDecoder("utf8", { fatal: true }).decode(
    xchacha20poly1305(key, data.subarray(0, 24), bytes(context)).decrypt(
      data.subarray(24),
    ),
  );
}
