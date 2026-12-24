// The key a linked device signs with (server/src/devices/linked/devices.rs): an ECDSA P-256 pair the /link page makes with WebCrypto, its
// private half not extractable, kept in this site's IndexedDB under the computer's name (one hub, one key: linking
// another later needs nothing more). Before each WebSocket the page signs the nonce the server just gave it.

const DATABASE = 'open-space-device';
const STORE = 'keys';
const ALGORITHM = { name: 'ECDSA', namedCurve: 'P-256' } as const;

function database(): Promise<IDBDatabase> {
  return new Promise((resolve, reject) => {
    const opening = indexedDB.open(DATABASE, 1);
    opening.onupgradeneeded = () => { opening.result.createObjectStore(STORE); };
    opening.onsuccess = () => resolve(opening.result);
    opening.onerror = () => reject(opening.error);
  });
}

async function inStore<T>(mode: IDBTransactionMode, act: (store: IDBObjectStore) => IDBRequest<T>): Promise<T> {
  const db = await database();
  try {
    return await new Promise<T>((resolve, reject) => {
      const request = act(db.transaction(STORE, mode).objectStore(STORE));
      request.onsuccess = () => resolve(request.result);
      request.onerror = () => reject(request.error);
    });
  } finally {
    db.close();
  }
}

export const base64url = (bytes: Uint8Array) => btoa(String.fromCharCode(...bytes)).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');

/** A new key, and its public half as the server takes it (the coordinates only). */
export async function newDeviceKey(): Promise<{ pair: CryptoKeyPair; publicKey: { kty: string; crv: string; x: string; y: string } }> {
  const pair = await crypto.subtle.generateKey(ALGORITHM, false, ['sign', 'verify']);
  const { kty = '', crv = '', x = '', y = '' } = await crypto.subtle.exportKey('jwk', pair.publicKey);
  return { pair, publicKey: { kty, crv, x, y } };
}

export const saveDeviceKey = (pair: CryptoKeyPair) => inStore('readwrite', (store) => store.put(pair, location.host)).then(() => undefined);

const savedKey = () => inStore<CryptoKeyPair | undefined>('readonly', (store) => store.get(location.host));

/**
 * What to open the WebSocket with: the proof ("<nonce>.<signature>"), or why there is none: this browser lost its key
 * (its site data was cleared), or the server no longer knows this device (revoked, or unused for 30 days). Throws when
 * the server cannot be reached.
 */
export async function deviceProof(): Promise<{ proof: string } | { missing: 'key' | 'device' }> {
  const pair = await savedKey().catch(() => undefined);
  if (!pair) return { missing: 'key' };
  const answer = await fetch('/device/challenge', { method: 'POST', cache: 'no-store' });
  if (answer.status === 401) return { missing: 'device' };
  if (!answer.ok) throw new Error(`challenge ${answer.status}`);
  const { nonce } = await answer.json() as { nonce: string };
  const signature = await crypto.subtle.sign({ name: 'ECDSA', hash: 'SHA-256' }, pair.privateKey, new TextEncoder().encode(nonce));
  return { proof: `${nonce}.${base64url(new Uint8Array(signature))}` };
}
