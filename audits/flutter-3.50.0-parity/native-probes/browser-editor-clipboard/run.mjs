import { spawn } from "node:child_process";
import { readFile } from "node:fs/promises";
import { createServer } from "node:http";
import { fileURLToPath } from "node:url";
import { setTimeout as pause } from "node:timers/promises";

const [chrome, ...options] = process.argv.slice(2);
if (!chrome) throw Error("pass a Chrome executable");
const profile = fileURLToPath(new URL("./isolated-profile", import.meta.url));
const files = new Map([
  ["/", ["index.html", "text/html"]],
  ["/browser_editor_clipboard.js", ["browser_editor_clipboard.js", "text/javascript"]],
  ["/browser_editor_clipboard_bg.wasm", ["browser_editor_clipboard_bg.wasm", "application/wasm"]],
]);
const server = createServer(async (req, res) => {
  const asset = files.get(new URL(req.url, "http://127.0.0.1").pathname);
  if (!asset) {
    res.writeHead(404).end();
    return;
  }
  res.writeHead(200, { "Content-Type": asset[1] });
  res.end(await readFile(new URL(asset[0], import.meta.url)));
});
await new Promise(resolve => server.listen(0, "127.0.0.1", resolve));
const origin = `http://127.0.0.1:${server.address().port}`;
const browser = spawn(chrome, [
  "--headless", "--remote-debugging-address=127.0.0.1", "--remote-debugging-port=0",
  "--disable-background-networking", "--disable-dev-shm-usage",
  `--user-data-dir=${profile}`, ...options, "about:blank",
], {stdio: "ignore"});

async function until(check, detail) {
  for (let i = 0; i < 120; i++) {
    const value = await check();
    if (value) return value;
    await pause(50);
  }
  throw Error(detail);
}

async function connect(uri) {
  const socket = new WebSocket(uri);
  await new Promise((resolve, reject) => {
    socket.addEventListener("open", resolve, { once: true });
    socket.addEventListener("error", reject, { once: true });
  });
  let id = 1;
  const pending = new Map();
  socket.addEventListener("message", event => {
    const reply = JSON.parse(event.data);
    if (!pending.has(reply.id)) return;
    const { resolve, reject } = pending.get(reply.id);
    pending.delete(reply.id);
    if (reply.error) reject(Error(JSON.stringify(reply.error)));
    else resolve(reply.result);
  });
  return {
    command(method, params = {}) {
      return new Promise((resolve, reject) => {
        pending.set(id, {resolve, reject});
        socket.send(JSON.stringify({id: id++, method, params}));
      });
    },
    close() { socket.close(); },
  };
}

let cdp;
let page;
try {
  const address = await until(async () => {
    try { return (await readFile(`${profile}/DevToolsActivePort`, "utf8")).trim().split("\n"); }
    catch { return null; }
  }, "Chromium did not start its isolated test profile");
  const port = address[0];
  cdp = await connect(`ws://127.0.0.1:${port}${address[1]}`);
  await cdp.command("Browser.grantPermissions", {
    origin, permissions: ["clipboardReadWrite", "clipboardSanitizedWrite"],
  });
  const targets = await (await fetch(`http://127.0.0.1:${port}/json/list`)).json();
  page = await connect(targets.find(target => target.type === "page").webSocketDebuggerUrl);
  await page.command("Page.navigate", {url: origin});
  await page.command("Page.bringToFront");

  const evaluate = async expression => {
    const result = await page.command("Runtime.evaluate", {
      expression, returnByValue: true, awaitPromise: true,
    });
    if (result.exceptionDetails) {
      throw Error(result.exceptionDetails.exception?.description ?? result.exceptionDetails.text);
    }
    return result.result.value;
  };
  await until(() => evaluate("!!window.probe"), "WASM fixture did not mount");
  const click = async id => {
    const point = await evaluate(`(() => {
      const r = document.getElementById(${JSON.stringify(id)}).getBoundingClientRect();
      return {x: r.x + r.width/2, y: r.y + r.height/2};
    })()`);
    for (const type of ["mousePressed", "mouseReleased"]) {
      await page.command("Input.dispatchMouseEvent", {
        type, ...point, button: "left", clickCount: 1,
      });
    }
  };

  const openWithPaste = async detail => {
    await click("openMenu");
    await until(() => evaluate("probe.hasPaste()"), detail);
  };

  // BrowserContextMenu original: disabling the real DOM menu allows an
  // In-framework programmatic menu only after acquiring editor focus.
  await evaluate("probe.setBrowserMenuEnabled(false)");
  if (await evaluate("probe.show()")) throw Error("an unfocused editor showed a toolbar");
  await evaluate("probe.focus(); probe.setBrowserMenuEnabled(true)");
  if (await evaluate("probe.show()")) throw Error("the framework competed with the enabled browser menu");
  await evaluate("probe.setBrowserMenuEnabled(false); probe.setText(''); probe.choose('system-only')");
  await click("copyExternal");
  await until(() => evaluate("probe.clipboard().then(x => x === 'system-only')"), "initial system clipboard write failed");
  if (!await evaluate("probe.show()")) throw Error("disabling the browser menu did not release programmatic EditableText.showToolbar");
  await until(() => evaluate("probe.hasPaste()"), "programmatic empty editor toolbar did not offer Paste");
  await evaluate("probe.hide(); probe.setText('blah')");
  if (!await evaluate("probe.show()")) throw Error("a populated focused editor could not reopen its toolbar");
  await until(() => evaluate("probe.hasPaste()"), "populated editor did not offer Clipboard Paste");
  await evaluate("probe.hide()");

  // There has been no Incular copy or native DOM paste in this fresh page.
  await evaluate("probe.reset(); probe.choose('system-only')");
  await click("copyExternal");
  await until(() => evaluate("probe.clipboard().then(x => x === 'system-only')"), "initial system clipboard write failed");
  await openWithPaste("open editor toolbar did not offer Paste for system-only data");
  await click("paste");
  await until(() => evaluate("probe.text() === '>system-only'"), "system-only paste failed");

  await click("copySeed");
  await until(() => evaluate("probe.clipboard().then(x => x === 'page-old')"), "seed copy did not reach Chrome");
  await evaluate("probe.choose('system-new')");
  await click("copyExternal");
  await until(() => evaluate("probe.clipboard().then(x => x === 'system-new')"), "external browser copy failed");
  await openWithPaste("toolbar did not show Paste after an external copy");
  await click("paste");
  const toolbarPaste = await until(() => evaluate("probe.text() !== '>' && probe.text()"), "toolbar did not finish reading clipboard");
  const problem = await evaluate("probe.error");
  if (problem) throw Error(problem);

  await evaluate("probe.reset(); document.querySelector('#canvas').focus()");
  await page.command("Input.dispatchKeyEvent", {
    type: "rawKeyDown", key: "v", code: "KeyV", modifiers: 2,
    windowsVirtualKeyCode: 86, nativeVirtualKeyCode: 86,
  });
  await page.command("Input.dispatchKeyEvent", {
    type: "keyUp", key: "v", code: "KeyV", modifiers: 2,
    windowsVirtualKeyCode: 86, nativeVirtualKeyCode: 86,
  });
  await until(() => evaluate("probe.text() === '>system-new'"), "trusted Ctrl+V did not receive the real system clipboard");
  console.log(`Toolbar: ${toolbarPaste}; trusted Ctrl+V: ${await evaluate("probe.text()")}`);
  if (toolbarPaste !== ">system-new") throw Error("toolbar Paste used the old page clipboard");

  await evaluate("probe.reset(); probe.choose('')");
  await openWithPaste("toolbar did not reflect the previously nonempty system clipboard");
  await click("copyExternal");
  await until(() => evaluate("probe.clipboard().then(x => x === '')"), "could not clear the synthetic system clipboard");
  await click("paste");
  await pause(150);
  if (await evaluate("probe.text()") !== ">") throw Error("an empty clipboard pasted stale text");

  await evaluate("probe.choose('system-restricted')");
  await click("copyExternal");
  await until(() => evaluate("probe.clipboard().then(x => x === 'system-restricted')"), "could not seed the denied read");
  await openWithPaste("toolbar did not offer Paste before permission revocation");
  await cdp.command("Browser.grantPermissions", {origin, permissions: ["clipboardSanitizedWrite"]});
  await click("paste");
  await until(() => evaluate("probe.errorCode() === 'paste_fail'"), "denied clipboard read was not reported");
  if (await evaluate("probe.text()") !== ">") throw Error("a denied clipboard pasted stale text");
  if (await evaluate("probe.error")) throw Error(await evaluate("probe.error"));
  console.log("PASS: fresh contents, trusted Ctrl+V, empty and denied system clipboard");
} finally {
  page?.close();
  cdp?.close();
  browser.kill();
  server.close();
}
