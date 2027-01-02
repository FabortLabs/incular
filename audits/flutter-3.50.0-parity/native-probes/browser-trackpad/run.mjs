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
  ["/browser_trackpad.js", ["browser_trackpad.js", "text/javascript"]],
  ["/browser_trackpad_bg.wasm", ["browser_trackpad_bg.wasm", "application/wasm"]],
]);
const server = createServer((request, response) => {
  const pathname = new URL(request.url, "http://localhost").pathname;
  const file = files.get(pathname)
    ?? (/^\/snippets\/[a-zA-Z0-9_./-]+\.js$/.test(pathname)
      && !pathname.includes("..") ? [pathname.slice(1), "text/javascript"] : null);
  if (!file) {
    response.writeHead(404).end();
    return;
  }
  try {
    const bytes = readFileSync(new URL(file[0], import.meta.url));
    response.setHeader("Content-Type", file[1]);
    response.end(bytes);
  } catch {
    response.writeHead(404).end();
  }
});
server.listen(0, "127.0.0.1");
await new Promise(resolve => server.once("listening", resolve));
const address = "http://127.0.0.1:" + server.address().port + "/";
const chromeLog = [];
const consoleLog = [];
const profile = fileURLToPath(new URL("./profile", import.meta.url));
const browser = spawn(chrome, [
  "--headless", "--disable-background-networking", "--disable-dev-shm-usage",
  "--enable-unsafe-swiftshader", "--use-angle=swiftshader", "--force-device-scale-factor=1.25", "--window-size=1000,700",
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
    if (result.exceptionDetails) throw Error(JSON.stringify(result.exceptionDetails));
    return result.result.value;
  }
  await waitFor(async () => {
    const state = await evaluate("({ready: window.ready, failed: window.failed})");
    if (state?.failed) throw Error("Application startup failed: " + JSON.stringify(state));
    return state?.ready;
  }, Boolean, "first frame", 60000);
  const dpr = await evaluate("devicePixelRatio");
  if (Math.abs(dpr - 1.25) > 0.001) throw Error("expected fractional DPR " + dpr);

  const near = (actual, expected, description, epsilon=0.001) => {
    if (Math.abs(actual - expected) > epsilon) {
      throw Error(description + ": " + actual + " != " + expected);
    }
  };
  let count = 0;
  async function wheel(dx, dy, mode=0, ctrl=false, legacyX=-3*dx, legacyY=-3*dy, shift=false) {
    const prevented = await evaluate(`(() => {
      const canvas = document.querySelector("#surface");
      const event = new WheelEvent("wheel", {
        bubbles: true, cancelable: true, clientX: 320, clientY: 240,
        deltaX: ${dx}, deltaY: ${dy}, deltaMode: ${mode}, ctrlKey: ${ctrl}, shiftKey: ${shift}
      });
      for (const [key,value] of Object.entries({wheelDeltaX:${legacyX}, wheelDeltaY:${legacyY},
                                              offsetX:320.25, offsetY:240.5})) {
        Object.defineProperty(event,key,{value});
      }
      canvas.dispatchEvent(event);
      return event.defaultPrevented;
    })()`);
    if (!prevented) throw Error("canvas wheel default was not prevented");
    count++;
    const rows = await waitFor(() => evaluate("trace()"), rows => rows.length >= count, "wheel signal");
    await delay(70);
    const copy = await evaluate("trace()");
    if (copy.length !== count) throw Error("duplicated/dropped wheel: " + JSON.stringify(copy));
    const last = rows[count-1];
    near(last.x, 320.25, "fractional cursor x");
    near(last.y, 240.5, "fractional cursor y");
    return last;
  }
  async function key(code, down, mods) {
    await send("Input.dispatchKeyEvent", {
      type: down ? "rawKeyDown" : "keyUp",
      key: "Control", code, location: code === "ControlLeft" ? 1 : 2,
      windowsVirtualKeyCode: code === "ControlLeft" ? 162 : 163, modifiers: mods,
    }, sessionId);
    await delay(30);
  }
  // One actual browser event per scroll sample, including the decaying
  // sequence a touchpad sends as momentum. No pan/zoom/inertia replay.
  let row = await wheel(3.75, 7.5);
  if (row.kind !== "Trackpad" || row.scale !== null) throw Error(JSON.stringify(row));
  near(row.zoom,1,"trackpad scroll does not zoom");
  near(row.dx,3,"trackpad logical dx");
  near(row.dy,6,"trackpad logical dy");
  near(row.tx,-3,"trackpad pan x");
  near(row.ty,-6,"trackpad pan y");
  for (const [x,y] of [[1.25,2.5],[0.625,1.25]]) row = await wheel(x,y);
  near(row.tx,-4.5,"momentum once x");
  near(row.ty,-9,"momentum once y");
  near(row.zoom,1,"momentum remains pan");
  const previous = row;
  row = await wheel(0,-40,0,true,0,120);
  near(row.scale,Math.exp(0.2),"synthetic Ctrl pinch scale");
  near(row.zoom,previous.zoom*row.scale,"viewer pinch zoom");
  near(row.dx,0,"pinch no duplicate horizontal scroll");
  near(row.dy,0,"pinch no duplicate vertical scroll");

  // Both physical Control keys: releasing one does not release the other.
  await key("ControlLeft",true,2);
  await key("ControlRight",true,2);
  await key("ControlLeft",false,2);
  // Element blur within the page is not a physical keyboard release.
  await evaluate("document.querySelector('#surface').dispatchEvent(new FocusEvent('blur'))");
  let before = row.zoom;
  row = await wheel(0,-120,0,true,0,120);
  if (row.kind !== "Mouse" || row.scale !== null) throw Error("physical Ctrl misclassified " + JSON.stringify(row));
  near(row.dy,-96,"physical Ctrl wheel distance");
  near(row.zoom,before*Math.exp(96/100),"real wheel still zooms");
  await key("ControlRight",false,0);
  row = await wheel(0,20,0,true,0,-60);
  near(row.scale,Math.exp(-0.1),"released Ctrl pinch");

  await key("ControlLeft",true,2);
  await evaluate("window.dispatchEvent(new Event('blur'))");
  row = await wheel(0,40,0,true,0,-120);
  near(row.scale,Math.exp(-0.2),"focus-loss clears physical Control");
  await key("ControlLeft",false,0);

  // CSS initial line height is 16px -> Flutter uses 4 physical pixels.
  row = await wheel(0,2.5,1,false,0,-7.5);
  near(row.dy,8,"line mode");
  // Winit discards page mode; the DOM hook must deliver it.
  row = await wheel(0,0.02,2,false,0,-0.06);
  near(row.dy,9.6,"page mode");

  // Ordinary wheel and horizontal/Shift trackpad remain distinct. The
  // latter pans both axes irrespective of a modifier.
  before = row.zoom;
  row = await wheel(120,0,0,false,-120,0);
  if (row.kind !== "Mouse" || row.scale !== null) throw Error(JSON.stringify(row));
  near(row.zoom,before,"horizontal mouse wheel not zoom");
  const oldX = row.tx;
  row = await wheel(2.5,0,0,false,-7.5,0,true);
  if (row.kind !== "Trackpad") throw Error(JSON.stringify(row));
  near(row.tx,oldX-2,"Trackpad Shift does not flip pan axes");
  near(row.zoom,before,"Trackpad Shift remains pan");

  // Do not intercept another DOM element. No additional runtime signal.
  const otherDefault = await evaluate(`(() => {
    const event=new WheelEvent("wheel",{bubbles:true,cancelable:true,deltaY:35});
    document.querySelector("#outside").dispatchEvent(event);
    return event.defaultPrevented;
  })()`);
  if (otherDefault) throw Error("outside wheel was intercepted");
  await delay(100);
  const last = await evaluate("trace()");
  if (last.length !== count) throw Error("unexpected extra momentum/outside events");
  console.log(`PASS ${count} browser wheel samples at DPR ${dpr}; pan, pinch, physical Ctrl sides/focus loss, line/page, mouse and Shift, no duplicate delivery.`);
} catch (error) {
  console.error(error, "\nBrowser console:\n" + consoleLog.join("\n"), "\nChrome stderr:\n" + chromeLog.join(""));
  process.exitCode = 1;
} finally {
  browser.kill();
  server.close();
}
