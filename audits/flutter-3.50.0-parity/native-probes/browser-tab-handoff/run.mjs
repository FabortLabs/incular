import assert from "node:assert/strict";
import {spawn} from "node:child_process";
import {readFileSync} from "node:fs";
import {createServer} from "node:http";
import {setTimeout as delay} from "node:timers/promises";
import {fileURLToPath} from "node:url";

const [chrome, ...options] = process.argv.slice(2);
if (!chrome) throw Error("Pass the Chrome executable");
const files = new Map([
  ["/", ["index.html", "text/html"]],
  ["/browser_tab_handoff.js", ["browser_tab_handoff.js", "text/javascript"]],
  ["/browser_tab_handoff_bg.wasm", ["browser_tab_handoff_bg.wasm", "application/wasm"]],
]);
const server = createServer((request, response) => {
  const file = files.get(new URL(request.url, "http://localhost").pathname);
  if (!file) {
    response.writeHead(404).end();
    return;
  }
  response.setHeader("Content-Type", file[1]);
  response.end(readFileSync(new URL(file[0], import.meta.url)));
});
server.listen(0, "127.0.0.1");
await new Promise(resolve => server.once("listening", resolve));
const address = "http://127.0.0.1:" + server.address().port + "/";
const chromeLog = [];
const consoleLog = [];
const profile = fileURLToPath(new URL("./profile", import.meta.url));
const browser = spawn(chrome, [
  "--headless", "--disable-background-networking", "--disable-dev-shm-usage",
  "--enable-unsafe-webgpu", "--enable-unsafe-swiftshader", "--use-angle=swiftshader",
  "--remote-debugging-pipe", "--user-data-dir=" + profile, ...options, address,
], {stdio: ["ignore", "ignore", "pipe", "pipe", "pipe"]});
browser.stderr.on("data", data => {
  chromeLog.push(data.toString());
  if (chromeLog.length > 25) chromeLog.shift();
});

const waiting = new Map();
let nextId = 0;
let incoming = "";
browser.stdio[4].setEncoding("utf8");
browser.stdio[4].on("data", data => {
  incoming += data;
  while (incoming.includes("\0")) {
    const end = incoming.indexOf("\0");
    const message = JSON.parse(incoming.slice(0, end));
    incoming = incoming.slice(end + 1);
    if (message.id !== undefined) {
      const waiter = waiting.get(message.id);
      if (!waiter) continue;
      waiting.delete(message.id);
      clearTimeout(waiter.timer);
      if (message.error) waiter.reject(Error(JSON.stringify(message.error)));
      else waiter.resolve(message.result);
    } else if (message.method === "Runtime.consoleAPICalled") {
      consoleLog.push(message.params.args.map(arg => arg.description ?? arg.value).join(" "));
      if (consoleLog.length > 25) consoleLog.shift();
    }
  }
});

function send(method, params = {}, sessionId) {
  const id = ++nextId;
  return new Promise((resolve, reject) => {
    const timer = setTimeout(() => {
      waiting.delete(id);
      reject(Error("Timed out calling " + method));
    }, 10_000);
    waiting.set(id, {resolve, reject, timer});
    browser.stdio[3].write(JSON.stringify({id, method, params, sessionId}) + "\0", error => {
      if (!error) return;
      clearTimeout(timer);
      waiting.delete(id);
      reject(error);
    });
  });
}

async function waitFor(observe, accepts, description, timeout = 8000) {
  const deadline = Date.now() + timeout;
  let latest;
  while (Date.now() < deadline) {
    latest = await observe();
    if (accepts(latest)) return latest;
    await delay(40);
  }
  throw Error(description + ": last observation: " + JSON.stringify(latest));
}

try {
  const target = await waitFor(async () => {
    const {targetInfos} = await send("Target.getTargets");
    return targetInfos.find(target => target.type === "page" && target.url === address);
  }, Boolean, "fixture page");
  const {sessionId} = await send("Target.attachToTarget", {targetId: target.targetId, flatten: true});
  await send("Runtime.enable", {}, sessionId);
  async function evaluate(expression) {
    const result = await send("Runtime.evaluate", {expression, returnByValue: true}, sessionId);
    if (result.exceptionDetails) throw Error(result.exceptionDetails.exception?.description ?? result.exceptionDetails.text);
    return result.result.value;
  }
  async function observe() {
    const state = await evaluate(`({
      app: window.routeFocused?.() ?? "not ready",
      page: document.activeElement?.id || document.activeElement?.tagName,
      error: window.routeError ?? null
    })`);
    if (state.error) throw Error(state.error);
    return state;
  }
  await waitFor(observe, state => state.app !== "not ready", "mounted Wasm application");
  async function first() {
    await evaluate("document.getElementById('surface').focus(); window.requestRouteFirst()");
    await waitFor(observe, state => state.app === "first" && state.page === "surface", "first retained target");
  }
  async function tab(reverse) {
    const key = {key: "Tab", code: "Tab", windowsVirtualKeyCode: 9, modifiers: reverse ? 8 : 0};
    await send("Input.dispatchKeyEvent", {...key, type: "keyDown"}, sessionId);
    await send("Input.dispatchKeyEvent", {...key, type: "keyUp"}, sessionId);
  }

  await first();
  await tab(false);
  await waitFor(observe, state => state.app === "editor" && state.page === "TEXTAREA", "Tab into the route editor");
  await tab(true);
  await waitFor(observe, state => state.app === "first" && state.page === "surface", "Shift+Tab stays inside the route");
  await tab(true);
  await waitFor(observe, state => state.app === "none" && state.page === "before", "reverse edge reaches the preceding HTML control");
  await first();
  await tab(false);
  await waitFor(observe, state => state.app === "editor" && state.page === "TEXTAREA", "Tab into the route editor again");
  await tab(false);
  await waitFor(observe, state => state.app === "none" && state.page === "after", "editor edge reaches the following HTML control");
  await delay(100);
  assert.deepEqual(await observe(), {app: "none", page: "after", error: null}, "later paint must not reclaim DOM focus");
  assert.equal(await evaluate("window.trustedTabs"), 5, "the five original keydowns are browser-trusted");
  console.log("PASS\nTrusted Tab and Shift+Tab stayed inside the mounted route until either edge, then reached the adjacent HTML controls.");
} catch (error) {
  console.error(error.stack);
  console.error(consoleLog.join("\n"));
  console.error(chromeLog.join(""));
  process.exitCode = 1;
} finally {
  for (const waiter of waiting.values()) clearTimeout(waiter.timer);
  server.close();
  browser.kill();
}
