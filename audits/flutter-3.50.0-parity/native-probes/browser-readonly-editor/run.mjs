import {spawn} from "node:child_process";
import {readFileSync} from "node:fs";
import {createServer} from "node:http";
import {setTimeout as delay} from "node:timers/promises";
import {fileURLToPath} from "node:url";

const [chrome, ...options] = process.argv.slice(2);
if (!chrome) throw Error("Pass the Chrome executable");
const files = new Map([
  ["/", ["index.html", "text/html"]],
  ["/browser_readonly_editor.js", ["browser_readonly_editor.js", "text/javascript"]],
  ["/browser_readonly_editor_bg.wasm", ["browser_readonly_editor_bg.wasm", "application/wasm"]],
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
  const original = "Lorem ipsum dolor sit amet";
  async function observe() {
    const state = await evaluate(`(() => {
      window.pump?.();
      const textarea = document.querySelector("textarea");
      return {
        app: window.snapshot?.() ?? "not ready",
        focused: document.activeElement === textarea && Boolean(textarea),
        readonly: textarea?.readOnly ?? null,
        value: textarea?.value ?? null,
        selection: textarea ? [textarea.selectionStart, textarea.selectionEnd, textarea.selectionDirection] : null,
        error: window.fixtureError ?? null
      };
    })()`);
    if (state.error) throw Error(state.error);
    return state;
  }
  await waitFor(observe, state => state.app !== "not ready", "mounted Wasm application");
  if (!await evaluate("window.nativeMenuGuardPassed === true")) throw Error("native menu guard did not run");
  console.log("PASS: browser-hosted iOS editor rejected a native system menu without changing focus, selection or input.");
  const point = await evaluate(`(() => {
    const rect = document.getElementById("surface").getBoundingClientRect();
    return {x: rect.left + 4, y: rect.top + 8};
  })()`);
  await send("Input.dispatchMouseEvent", {...point, type: "mousePressed", button: "left", clickCount: 1}, sessionId);
  await send("Input.dispatchMouseEvent", {...point, type: "mouseReleased", button: "left", clickCount: 1}, sessionId);
  await waitFor(observe, state => state.focused && state.readonly && state.value === original, "read-only DOM client");
  await evaluate("window.fixtureTextarea = document.querySelector('textarea'); window.select_first_five()");
  await waitFor(observe, state => state.app === original + "|0:5|true" && state.selection[1] === 5, "local selection mirrors into DOM");
  await evaluate("window.fixtureTextarea.setSelectionRange(0, 3, 'forward')");
  await waitFor(observe, state => state.app === original + "|0:3|true", "DOM selection updates only the retained range");

  await send("Input.insertText", {text: "should not be inserted"}, sessionId);
  await evaluate(`window.fixtureTextarea.dispatchEvent(new CompositionEvent("compositionend", { data: "ignored" }))`);
  await delay(120);
  const blocked = await observe();
  if (blocked.app !== original + "|0:3|true" || blocked.value !== original) {
    throw Error("read-only text or selection changed: " + JSON.stringify(blocked));
  }
  await evaluate("window.set_read_only(false)");
  await waitFor(observe, state => state.focused && state.readonly === false && state.app === original + "|0:3|true", "writable configuration on same focus");
  if (!await evaluate("document.activeElement === window.fixtureTextarea")) {
    throw Error("read-only flag change remounted the DOM field");
  }
  await evaluate("window.obscure_read_only()");
  await waitFor(observe, state => state.focused && state.readonly && state.value === " " && state.app === original + "|0:3|true",
    "obscured read-only field never mirrors its value into a plain textarea");
  console.log("PASS: actual Incular textarea kept focus, synchronized selection, rejected text/composition and toggled readOnly in place.");
  if (await evaluate("window.offers_semantic_paste() || window.clipboardReads !== 0")) {
    throw Error("read-only browser editor must not offer or read Paste");
  }
  await evaluate("window.set_read_only(false)");
  await waitFor(async () => {
    await observe();
    return evaluate("window.offers_semantic_paste()");
  }, Boolean, "writable password editor offers semantic Paste");
  if (!await evaluate("window.show_custom_toolbar()")) throw Error("toolbar did not open");
  await observe();
  await delay(120);
  if (await evaluate("window.clipboardReads") !== 0) throw Error("opening the toolbar read the clipboard");
  if (!await evaluate("window.toolbar_has_paste()")) throw Error("toolbar omitted Paste");
  if (!await evaluate("window.semantic_paste()")) throw Error("semantic Paste was rejected");
  await waitFor(observe, state => state.app === "PASTEem ipsum dolor sit amet|5:5|true", "one explicit semantic clipboard read");
  if (await evaluate("window.clipboardReads") !== 1) throw Error("explicit Paste must read exactly once");
  console.log("PASS: browser semantics and toolbar offered Paste without a preflight read; explicit Paste read once.");

  const afterQueuedEdit = await evaluate(`(() => {
    const retired = document.activeElement;
    window.retiredTextarea = retired;
    // The browser accepted an edit while A was still attached. The
    // runtime processes the focus switch before the host drains it.
    retired.dispatchEvent(new InputEvent("input", { inputType: "insertText", data: "late" }));
    retired.dispatchEvent(new InputEvent("input", { inputType: "deleteContentBackward" }));
    window.focus_other_before_draining();
    window.pump();
    return window.other_snapshot();
  })()`);
  if (afterQueuedEdit !== "Second|true") {
    throw Error("queued edit consulted the new editor: " + afterQueuedEdit);
  }
  const afterRetiredEvent = await evaluate(`(() => {
    window.retiredTextarea.dispatchEvent(new CompositionEvent("compositionend", { data: "retired" }));
    window.pump();
    return window.other_snapshot();
  })()`);
  if (afterRetiredEvent !== "Second|true") {
    throw Error("retired textarea targeted the replacement editor: " + afterRetiredEvent);
  }
  await send("Input.insertText", {text: "fresh"}, sessionId);
  await waitFor(async () => {
    await observe();
    return evaluate("window.other_snapshot()");
  }, state => state.includes("fresh") && state.endsWith("|true"), "replacement editor receives fresh text");
  await evaluate(`(() => {
    const current = document.activeElement;
    current.dispatchEvent(new CompositionEvent("compositionstart"));
    current.dispatchEvent(new CompositionEvent("compositionupdate", { data: "字" }));
    current.dispatchEvent(new CompositionEvent("compositionend", { data: "字" }));
  })()`);
  await waitFor(async () => {
    await observe();
    return evaluate("window.other_snapshot()");
  }, state => state.includes("fresh") && state.includes("字") && state.endsWith("|true"),
     "replacement editor receives its own completed composition");
  console.log("PASS: queued edits and events from a retired textarea stay out of the replacement editor.");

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
