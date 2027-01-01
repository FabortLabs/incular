// Keeps the secrets for `web.rs`: encrypted in IndexedDB, with a key that the
// browser stores but gives to no script.

const promised = (request) =>
  new Promise((resolve, reject) => {
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });

// Runs `work` with the store and waits until the browser has saved it.
async function transact(name, mode, work) {
  const opening = indexedDB.open(name, 1);
  opening.onupgradeneeded = () => {
    opening.result.createObjectStore("keys");
    opening.result.createObjectStore("values");
  };
  const database = await promised(opening);
  try {
    const transaction = database.transaction(["keys", "values"], mode);
    const saved = new Promise((resolve, reject) => {
      transaction.oncomplete = resolve;
      transaction.onabort = () => reject(transaction.error);
    });
    const [result] = await Promise.all([
      work(transaction.objectStore("values"), transaction.objectStore("keys")),
      saved,
    ]);
    return result;
  } finally {
    database.close();
  }
}

export const isAvailable = () =>
  typeof indexedDB !== "undefined" && globalThis.crypto?.subtle !== undefined;

export async function get(name, key) {
  const [secret, saved] = await transact(name, "readonly", (values, keys) =>
    Promise.all([promised(keys.get("key")), promised(values.get(key))]),
  );
  if (!secret || !saved) return undefined;
  const value = await crypto.subtle.decrypt({ name: "AES-GCM", iv: saved.iv }, secret, saved.data);
  return new Uint8Array(value);
}

export async function set(name, key, value) {
  // A view of the app's memory, which may move while this waits.
  value = value.slice();
  const fresh = await crypto.subtle.generateKey({ name: "AES-GCM", length: 256 }, false, [
    "encrypt",
    "decrypt",
  ]);
  // Another tab may have saved a key first.
  const secret = await transact(name, "readwrite", async (_, keys) => {
    const known = await promised(keys.get("key"));
    if (!known) keys.put(fresh, "key");
    return known ?? fresh;
  });
  const iv = crypto.getRandomValues(new Uint8Array(12));
  const data = await crypto.subtle.encrypt({ name: "AES-GCM", iv }, secret, value);
  await transact(name, "readwrite", (values) => promised(values.put({ iv, data }, key)));
}

export const remove = (name, key) =>
  transact(name, "readwrite", (values) => promised(values.delete(key)));

// The key stays, because another tab may be saving with it.
export const clear = (name) =>
  transact(name, "readwrite", (values) => promised(values.clear()));
