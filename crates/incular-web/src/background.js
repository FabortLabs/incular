// Background tasks for `background.rs`. The page keeps the schedules and runs
// the tasks while it is open. To run them after it was closed, it names a
// worker file of the app's own, next to its other scripts:
//
//   <meta name="incular-worker" content="incular-worker.js">
//
//   import init from "./app.js";
//   self.incular = init;
//
// That imports this file too. A worker can import only what is written in its
// file, so no file of Incular's could load the app there.

const inWorker =
  typeof ServiceWorkerGlobalScope !== "undefined" &&
  self instanceof ServiceWorkerGlobalScope;

// The directory of the app's scripts: `wasm-bindgen` writes this file to
// `snippets/incular-web-<hash>/src/`.
const root = new URL("../../../", import.meta.url).href;
const name = `${root}incular-background`;
const TAG = "incular";
// A one-time sync comes as soon as there is a network, so tasks that are due
// much later cannot wait for one.
const SOON = 30 * 60 * 1000;

// The app is started for its tasks only, and has no page.
export const in_worker = () => inWorker;

// ---------------------------------------------------------------------------
// What the tasks leave behind, for the page and the worker alike.

let database;

const answer = (request) =>
  new Promise((resolve, reject) => {
    request.onsuccess = () => resolve(request.result);
    request.onerror = () => reject(request.error);
  });

function open() {
  database ??= new Promise((resolve, reject) => {
    const request = indexedDB.open(name, 1);
    request.onupgradeneeded = () => request.result.createObjectStore("tasks");
    request.onsuccess = () => {
      // The browser closes it when the user clears the site's data.
      request.result.onclose = () => {
        database = undefined;
      };
      resolve(request.result);
    };
    request.onerror = () => reject(request.error);
  });
  database.catch(() => {
    database = undefined;
  });
  return database;
}

export async function load() {
  const tasks = (await open()).transaction("tasks").objectStore("tasks");
  return answer(tasks.getAll());
}

export async function save(task, record) {
  const change = (await open()).transaction("tasks", "readwrite");
  const tasks = change.objectStore("tasks");
  if (record === undefined) tasks.delete(task);
  else tasks.put(record, task);
  await new Promise((resolve, reject) => {
    change.oncomplete = resolve;
    change.onabort = () => reject(change.error);
  });
}

// ---------------------------------------------------------------------------
// One page, or the worker, runs a task at a time. The browser takes a lock away
// from those that are closed.

const held = new Map();
let locks = 0;

// Returns a number for `unlock`, or 0 if another page runs the task.
export function lock(task) {
  const id = ++locks;
  // Pages that are not served securely have no locks, and no worker either.
  if (!navigator.locks) return Promise.resolve(id);
  return new Promise((resolve, reject) => {
    navigator.locks
      .request(`${name}/${task}`, { ifAvailable: true }, (lock) => {
        if (!lock) return resolve(0);
        return new Promise((release) => {
          held.set(id, release);
          resolve(id);
        });
      })
      .catch(reject);
  });
}

export function unlock(id) {
  held.get(id)?.();
  held.delete(id);
}

// ---------------------------------------------------------------------------
// The page's part in tasks that run after it was closed.

const file = () => {
  const content = inWorker ? null : document.querySelector('meta[name="incular-worker"]')?.content;
  return content ? new URL(content, document.baseURI) : undefined;
};

const workers = () => {
  try {
    return navigator.serviceWorker;
  } catch {
    // The page is in a sandboxed frame.
    return undefined;
  }
};

// Whether the browser can start the app after its page was closed.
export const can_start = () => !!file() && !!workers() && "SyncManager" in globalThis;

let registration;

// Registered with the first schedule, as an app without any needs no worker.
function register() {
  registration ??= workers().register(file(), { type: "module" }).then(
    // It takes no part before it is active.
    async (registration) => {
      const starting = registration.installing ?? registration.waiting;
      if (registration.active || !starting) return registration;
      await new Promise((resolve, reject) => {
        const check = () => {
          if (starting.state === "activated") resolve();
          if (starting.state === "redundant") reject(new Error("the worker did not start"));
        };
        starting.addEventListener("statechange", check);
        check();
      });
      return registration;
    },
  );
  registration.catch((error) => {
    registration = undefined;
    console.warn("Incular's worker for background tasks did not start:", error);
  });
  return registration;
}

// The times at which tasks that need a network are due.
let waiting = [];
let interval = 0;

const waits = () => waiting.some((due) => due <= Date.now() + SOON);

// `due` as `waiting`. `every` is the shortest interval between two runs of a
// task, or 0. Both in milliseconds.
export async function arrange(due, every) {
  waiting = due;
  if (inWorker || !can_start() || (every === 0 && due.length === 0 && !registration)) return;
  const worker = await register();
  if (every === interval || !worker.periodicSync) return;
  interval = every;
  // Granted by itself to an app that the user installed and uses.
  const { state } = await navigator.permissions.query({ name: "periodic-background-sync" });
  if (state !== "granted") return;
  if (every > 0) await worker.periodicSync.register(TAG, { minInterval: every });
  else await worker.periodicSync.unregister(TAG);
}

// Has the browser start the worker once there is a network.
export async function wait_for_network() {
  if (inWorker || !can_start() || !waits()) return;
  const worker = await register();
  // Refused if the user turned it off for the site.
  await worker.sync.register(TAG).catch((error) => {
    console.warn("the browser does not wait for a network:", error);
  });
}

// Calls `check` when tasks may be able to run.
export function watch(check) {
  addEventListener("online", check);
  document.addEventListener("visibilitychange", () => {
    if (document.visibilityState === "visible") check();
    // Nobody can tell whether the page comes back.
    else wait_for_network().catch(() => {});
  });
}

// ---------------------------------------------------------------------------
// In the worker.

let serving;
const served = new Promise((resolve) => {
  serving = resolve;
});

// The app is ready: `run` runs the tasks that are due.
export const serve = (run) => serving(run);

let started;

async function work() {
  if (!self.incular) throw new Error("incular-worker.js does not set self.incular");
  // The app's `main` ends with `serve`.
  started ??= self.incular();
  try {
    await started;
  } catch (error) {
    started = undefined;
    // The server may have a newer version of the app than this worker.
    self.registration.update().catch(() => {});
    throw error;
  }
  await (await served)();
  // The browser tries again some minutes later when an event fails.
  if (waits()) throw new Error("some background tasks have to run again");
}

if (inWorker) {
  addEventListener("install", () => skipWaiting());
  for (const kind of ["sync", "periodicsync"]) {
    addEventListener(kind, (event) => {
      if (event.tag === TAG) event.waitUntil(work());
    });
  }
}
