// Keeps the screen on for `screen.rs`. The browser takes the lock away when it
// hides the page, so this takes it again when the page comes back.

let wanted = false;
let watches = false;
let lock = null;

export function can_keep_on() {
  return "wakeLock" in navigator;
}

export async function keep_on() {
  wanted = true;
  if (!watches) {
    watches = true;
    document.addEventListener("visibilitychange", () => {
      // The browser may refuse again. The next time the page shows is a new
      // chance.
      take().catch(() => {});
    });
  }
  await take();
}

export function let_go() {
  wanted = false;
  lock?.release();
  lock = null;
}

async function take() {
  if (!wanted || document.visibilityState !== "visible" || holds()) return;
  const taken = await navigator.wakeLock.request("screen");
  // Much can happen meanwhile.
  if (wanted && !holds()) lock = taken;
  else await taken.release();
}

function holds() {
  return lock !== null && !lock.released;
}
