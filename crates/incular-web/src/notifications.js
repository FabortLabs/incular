// Shows notifications for `notifications.rs`. The page imports this file and
// also starts it as a service worker: only a worker can show notifications in
// Chrome for Android, give them buttons, and open a page that was closed.
//
// `wasm-bindgen` writes it to `snippets/incular-web-<hash>/src/`, and the hash
// changes with the version. So the page finds the workers of earlier versions
// by the directory above.

const inWorker =
  typeof ServiceWorkerGlobalScope !== "undefined" &&
  self instanceof ServiceWorkerGlobalScope;

if (inWorker) {
  // The first worker of the page may show at once.
  addEventListener("install", () => skipWaiting());
  addEventListener("notificationclick", (event) => {
    event.notification.close();
    event.waitUntil(respond(event.notification.data, event.action));
  });
}

// Keeps the response for a page that is still loading, or not yet open, and
// brings that page to the front.
async function respond(data, action) {
  const response = action ? data.actions.find(([id]) => id === action)?.[1] : data.tap;
  if (!response) return;
  const box = await caches.open(data.box);
  // Any address of its own will do.
  await box.put(`${data.box}/${crypto.randomUUID()}`, new Response(response));
  const page = await openPage(data.box);
  if (page) {
    page.postMessage({ incularCollect: data.box });
    // Fails if the user took too long. The page has the response anyway.
    await page.focus().catch(() => {});
  } else {
    // The browser may refuse, such as when the user took too long. An open page
    // that was too busy to answer then takes the response once it can.
    await clients.openWindow(data.open).catch(async () => {
      for (const page of await clients.matchAll({ type: "window", includeUncontrolled: true })) {
        page.postMessage({ incularCollect: data.box });
      }
    });
  }
}

// Finds an open page of the app. Its address does not tell: other pages of the
// site may have a similar one, and the app's changes with its routes. So the
// worker asks them all. A page that sleeps does not answer in time, and the
// browser lets a click open another one only for about two seconds.
async function openPage(box) {
  const pages = await clients.matchAll({ type: "window", includeUncontrolled: true });
  return new Promise((resolve) => {
    setTimeout(resolve, 1200);
    for (const page of pages) {
      const { port1, port2 } = new MessageChannel();
      port1.onmessage = () => resolve(page);
      page.postMessage({ incularAsk: box }, [port2]);
    }
    if (pages.length === 0) resolve();
  });
}

// The directory of the app's scripts.
const root = new URL("../../../", import.meta.url).href;
const box = `${root}incular-notifications`;
// What shows without a worker, by its id.
const shown = new Map();
let deliver;
let worker;

// Runs `work` while no other tab of the app shows or lists notifications.
// Chrome keeps a notification before it displays it, and forgets one that is not
// on the screen when any tab or worker asks for the list: a click on it is lost.
const alone = (work) => (navigator.locks ? navigator.locks.request(box, work) : work());

const workers = () => {
  try {
    return navigator.serviceWorker;
  } catch {
    // The page is in a sandboxed frame.
    return undefined;
  }
};

// Whether notifications can have buttons, and open the page again.
export const has_actions = () => (inWorker || !!workers()) && (globalThis.Notification?.maxActions ?? 0) > 0;
export const can_launch = () => !!workers();

// Hands every response to `callback`, also those from before.
export function listen(callback) {
  deliver = callback;
  workers()?.addEventListener("message", (event) => {
    if (event.data?.incularAsk === box) event.ports[0].postMessage(true);
    if (event.data?.incularCollect === box) collect();
  });
  // Without this, messages to a page that still loads wait.
  workers()?.startMessages();
  // It was too busy or asleep to answer the worker in time.
  document.addEventListener("visibilitychange", () => {
    if (!document.hidden) collect();
  });
  collect();
}

async function collect() {
  // There is no cache on pages that are not served securely.
  if (!globalThis.caches || !(await caches.has(box).catch(() => false))) return;
  const responses = await caches.open(box);
  for (const request of await responses.keys()) {
    const response = await responses.match(request);
    // Another tab of the app may be as fast.
    if (response && (await responses.delete(request))) deliver(await response.text());
  }
}

// The app's workers: this one and those of its earlier versions.
async function registrations() {
  const all = (await workers()?.getRegistrations().catch(() => [])) ?? [];
  const here = new URL("./", import.meta.url).href;
  return all.filter(
    ({ scope }) => scope === here || scope.startsWith(`${root}snippets/incular-web-`),
  );
}

// The app's worker for background tasks, which may have shown some. See
// `background.js`.
async function tasks() {
  const file = document.querySelector('meta[name="incular-worker"]')?.content;
  if (!file) return [];
  const { href } = new URL("./", new URL(file, document.baseURI));
  const all = (await workers()?.getRegistrations().catch(() => [])) ?? [];
  return all.filter(({ scope }) => scope === href);
}

async function start() {
  const file = new URL("notifications.js", import.meta.url);
  const registration = await workers().register(file, { type: "module" });
  if (!registration.active) {
    const starting = registration.installing ?? registration.waiting;
    await new Promise((resolve, reject) => {
      const check = () => {
        if (starting.state === "activated") resolve();
        if (starting.state === "redundant") reject(new Error("the service worker did not start"));
      };
      starting.addEventListener("statechange", check);
      check();
    });
  }
  await alone(async () => {
    for (const old of await registrations()) {
      if (old.scope !== registration.scope && (await old.getNotifications()).length === 0) {
        old.unregister();
      }
    }
  });
  return registration;
}

// A worker that can show, or undefined. The one that started may be gone: a page
// with a newer version of the app removes it.
async function active() {
  if (inWorker) return self.registration;
  if (!workers()) return undefined;
  const known = await worker?.catch(() => undefined);
  if (known?.active) return known;
  worker = start();
  try {
    return await worker;
  } catch (error) {
    worker = undefined;
    // Any version's worker reads the data of any other. The server may no longer
    // have this one's file.
    const other = (await registrations()).find((registration) => registration.active);
    // Such as a browser that does not know modules in workers, or a server that
    // does not have the file.
    if (!other) console.warn("Incular's notification worker did not start:", error);
    return other;
  }
}

// The address that opens the app again.
function address() {
  // The worker's file is in the directory of the page.
  if (inWorker) return registration.scope;
  const base = document.querySelector("base[href]") && document.baseURI;
  return base || location.href.split("#")[0];
}

// Shows a notification. `tap` is the response to a click, and `actions` has the
// id, label and response of each button, one after the other.
export async function show(id, title, body, silent, tap, actions) {
  const options = { body, tag: id, ...(silent ? { silent } : { renotify: true }) };
  const registration = await active();
  if (registration) {
    const buttons = [];
    const responses = [];
    for (let index = 0; index < actions.length; index += 3) {
      const [action, title, response] = actions.slice(index, index + 3);
      buttons.push({ action, title });
      responses.push([action, response]);
    }
    await alone(async () => {
      const others = inWorker ? [] : [...(await registrations()), ...(await tasks())];
      for (const other of others) {
        if (other.scope !== registration.scope) await close(other, id);
      }
      await registration.showNotification(title, {
        ...options,
        actions: buttons,
        data: { tap, actions: responses, box, open: address() },
      });
    });
    return;
  }
  if (actions.length > 0) throw new Error("buttons need Incular's notification worker");
  const notification = new Notification(title, options);
  await new Promise((resolve, reject) => {
    notification.onshow = resolve;
    notification.onerror = () => reject(new Error("the browser did not show the notification"));
  });
  shown.set(id, notification);
  notification.onclose = () => {
    if (shown.get(id) === notification) shown.delete(id);
  };
  notification.onclick = () => {
    notification.close();
    window.focus();
    deliver(tap);
  };
}

async function close(registration, id) {
  const options = id === undefined ? {} : { tag: id };
  for (const notification of await registration.getNotifications(options)) notification.close();
}

// Takes the notification `id` away, or all.
export async function cancel(id) {
  for (const [name, notification] of shown) {
    if (id === undefined || name === id) notification.close();
  }
  await alone(async () => {
    // A worker cannot reach the others.
    const all = inWorker ? [self.registration] : [...(await registrations()), ...(await tasks())];
    for (const registration of all) await close(registration, id);
  });
}
