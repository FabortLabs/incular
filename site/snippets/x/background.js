export const hello = (value) => value;
const inWorker = typeof ServiceWorkerGlobalScope !== "undefined" && self instanceof ServiceWorkerGlobalScope;
const open = () => new Promise((resolve, reject) => {
  const request = indexedDB.open("trial", 1);
  request.onupgradeneeded = () => request.result.createObjectStore("log", { autoIncrement: true });
  request.onsuccess = () => resolve(request.result);
  request.onerror = () => reject(request.error);
});
export async function log(entry) {
  const db = await open();
  await new Promise((resolve) => { const t = db.transaction("log", "readwrite"); t.objectStore("log").add(entry); t.oncomplete = resolve; });
  db.close();
}
export async function read() {
  const db = await open();
  const all = await new Promise((resolve) => { const r = db.transaction("log").objectStore("log").getAll(); r.onsuccess = () => resolve(r.result); });
  db.close();
  return all;
}
globalThis.trialLog = read;
if (inWorker) {
  addEventListener("install", () => skipWaiting());
  addEventListener("activate", (event) => event.waitUntil(clients.claim()));
  const run = async (kind, tag) => {
    const pages = (await clients.matchAll({ type: "window", includeUncontrolled: true })).length;
    let dynamic; try { await import("./other.js"); dynamic = "works"; } catch (error) { dynamic = String(error); }
    let value; try { value = await self.incular(); } catch (error) { value = String(error); }
    const lock = await navigator.locks.request("trial", { ifAvailable: true }, async (lock) => !!lock);
    await new Promise((resolve) => setTimeout(resolve, 1500));
    await log({ kind, tag, pages, value, dynamic, lock, window: typeof window, document: typeof document, localStorage: typeof localStorage, online: navigator.onLine });
  };
  addEventListener("sync", (event) => event.waitUntil(run("sync", event.tag)));
  addEventListener("periodicsync", (event) => event.waitUntil(run("periodicsync", event.tag)));
}
