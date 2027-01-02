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
  ["/mouse_look.js", ["mouse_look.js", "text/javascript"]],
  ["/mouse_look_bg.wasm", ["mouse_look_bg.wasm", "application/wasm"]],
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
    } else if (["Runtime.exceptionThrown","Inspector.targetCrashed","Page.javascriptDialogOpening","Target.detachedFromTarget"].includes(message.method)) {
      consoleLog.push(message.method+" "+JSON.stringify(message.params).slice(0,400));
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
      reject(Error("Timed out calling " + method + " " + JSON.stringify(params).slice(0,150)));
    }, 30_000);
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

  const relative = rows => rows.filter(r=>r.kind==="relative");
  const result = rows => rows.filter(r=>r.kind==="result");
  async function checkLock() { return await evaluate("document.pointerLockElement === document.getElementById('app')"); }
  async function waitLock(expected) { await waitFor(checkLock,v=>v===expected,"actual pointer lock "+expected,8000); }
  async function awaitResult(after, mode, ok) {
    return await waitFor(async()=>result(await evaluate("trace()")).slice(after).find(r=>r.mode===mode), r=>r?.ok===ok, "operation result "+mode+" "+ok,8000);
  }
  async function synthetic(dx,dy,kind="mouse") {
    await evaluate(`(() => {
       const p=new PointerEvent("pointermove",{pointerType:"${kind}",pointerId:15,clientX:180,clientY:180,bubbles:true,cancelable:true,button:-1,buttons:0});
       Object.defineProperties(p,{movementX:{value:${dx}},movementY:{value:${dy}}});
       document.querySelector("#app").dispatchEvent(p);
    })()`);
    await delay(100);
  }
  async function trustedClick() {
    await evaluate("arm_lock()");
    console.log("  armed");
    await send("Input.dispatchMouseEvent",{type:"mousePressed",x:180,y:160,button:"left",buttons:1,clickCount:1},sessionId);
    console.log("  pressed");
    await send("Input.dispatchMouseEvent",{type:"mouseReleased",x:180,y:160,button:"left",buttons:0,clickCount:1},sessionId);
    console.log("  released");
  }

  async function touchSequence(id) {
    const old=(await evaluate("trace()")).length;
    for(const [type,button,buttons,x] of [["pointerdown",0,1,160],["pointermove",-1,1,175],["pointerup",0,0,175]]) {
      await evaluate(`document.querySelector("#app").dispatchEvent(new PointerEvent("${type}",{pointerType:"touch",pointerId:${id},button:${button},buttons:${buttons},clientX:${x},clientY:160,pressure:.4,bubbles:true,cancelable:true}))`);
      await delay(100);
    }
    return (await evaluate("trace()")).slice(old).filter(row=>row.pointerKind==="Touch").map(row=>row.kind);
  }
  console.log("stage: non-gesture rejection");
  // A programmatic request without a real activation must report rejection.
  await evaluate("lock_without_gesture()");
  await awaitResult(0,"Locked",false);
  await waitLock(false);
  let rows=await evaluate("trace()");
  await synthetic(99,-50);
  assert.equal(relative(await evaluate("trace()")).length, relative(rows).length);
  let before=result(await evaluate("trace()")).length;
  console.log("stage: trusted click");
  await trustedClick();
  await waitLock(true);
  console.log("  DOM lock confirmed");
  await awaitResult(before,"Locked",true);
  console.log("  operation success");
  // The trusted CDP button-release can generate a separate native motion
  // while the browser acquires lock. Let that actual event settle before
  // measuring the exact synthetic movement packets.
  await delay(250);
  const initial=await evaluate("({rows:trace().length,raw:rawMouseMotion.length})");
  console.log("stage: relative samples");
  await synthetic(7,-11);
  await synthetic(-3,5);
  const observed=await waitFor(async()=>await evaluate(`({rows:trace().slice(${initial.rows}),raw:rawMouseMotion.slice(${initial.raw})})`),
    v=>relative(v.rows).length>=2&&relative(v.rows).length===v.raw.length,
    "one relative event per actual locked DOM movement",10000);
  // CDP's trusted mouse release may cause a separate genuine browser
  // movement after lock acquisition. Verify the native event itself rather
  // than mislabeling it as an extra application-generated delta.
  assert.deepEqual(observed.raw.filter(r=>!r[2]).map(r=>r.slice(0,2)), [[7,-11],[-3,5]]);
  assert.deepEqual(relative(observed.rows).map(r=>[r.x,r.y]), observed.raw.map(r=>r.slice(0,2)));
  assert.equal(observed.rows.filter(r=>r.kind==="ordinary"&&r.pointerKind==="Mouse").length,0);
  let count;
  count=relative(await evaluate("trace()")).length;
  console.log("stage: pen excluded");
  await synthetic(32,41,"pen");
  assert.equal(relative(await evaluate("trace()")).length,count);
  console.log("stage: external unlock");
  // Browser-owned external unlock, not an Incular request, ends delivery.
  await evaluate("document.exitPointerLock()");
  await waitLock(false);
  await delay(120);
  count=relative(await evaluate("trace()")).length;
  await synthetic(17,19);
  assert.equal(relative(await evaluate("trace()")).length,count);
  // Use trusted input again; re-lock must work with a fresh generation.
  before=result(await evaluate("trace()")).length;
  console.log("stage: trusted click");
  await trustedClick();
  await waitLock(true);
  console.log("  DOM lock confirmed");
  await awaitResult(before,"Locked",true);
  console.log("  operation success");
  await synthetic(2,3);
  assert.deepEqual(relative(await evaluate("trace()")).at(-1).x,2);
  console.log("stage: Escape");
  // Escape ends the actual lock (native browser or Incular key route).
  await send("Input.dispatchKeyEvent",{type:"rawKeyDown",key:"Escape",code:"Escape",windowsVirtualKeyCode:27},sessionId);
  await send("Input.dispatchKeyEvent",{type:"keyUp",key:"Escape",code:"Escape",windowsVirtualKeyCode:27},sessionId);
  await waitLock(false);
  await delay(120);
  before=result(await evaluate("trace()")).length;
  console.log("stage: trusted click");
  await trustedClick();
  await waitLock(true);
  console.log("  DOM lock confirmed");
  await awaitResult(before,"Locked",true);
  console.log("  operation success");
  console.log("stage: focus loss");
  // Focus loss has to release the actual native pointer lock.
  await evaluate("document.getElementById('outside').focus()");
  await waitLock(false);
  await delay(120);
  count=relative(await evaluate("trace()")).length;
  await synthetic(17,19);
  assert.equal(relative(await evaluate("trace()")).length,count);
  before=result(await evaluate("trace()")).length;
  console.log("stage: trusted click");
  await trustedClick();
  await waitLock(true);
  console.log("  DOM lock confirmed");
  await awaitResult(before,"Locked",true);
  console.log("  operation success");
  before=result(await evaluate("trace()")).length;
  await evaluate("unlock()");
  await waitLock(false);
  await awaitResult(before,"None",true);
  await delay(120);
  console.log("stage: sandbox denial");
  // A real platform denial: sandboxed frame lacks allow-pointer-lock.
  // The click is trusted and activated, so this exercises browser rejection
  // rather than the earlier non-activation guard.
  await evaluate(`(() => {
    const frame=document.createElement("iframe");frame.id="denied";
    frame.sandbox="allow-scripts allow-same-origin";
    frame.style="position:fixed;left:0;top:0;width:700px;height:520px;z-index:10;border:0";
    frame.src="/";document.body.append(frame);
  })()`);
  await waitFor(async()=>await evaluate("!!document.querySelector('#denied').contentWindow.ready"),Boolean,"sandboxed app first frame",60000);
  await evaluate("document.querySelector('#denied').contentWindow.arm_lock()");
  await send("Input.dispatchMouseEvent",{type:"mousePressed",x:180,y:160,button:"left",buttons:1,clickCount:1},sessionId);
  await send("Input.dispatchMouseEvent",{type:"mouseReleased",x:180,y:160,button:"left",buttons:0,clickCount:1},sessionId);
  const denied=await waitFor(async()=>await evaluate("document.querySelector('#denied').contentWindow.trace().find(r=>r.kind==='result')"),r=>r?.ok===false,"sandbox denial",10000);
  assert.equal(denied.error,"RejectedByPlatform");
  assert.equal(await evaluate("document.querySelector('#denied').contentDocument.pointerLockElement===null"),true);
  await evaluate("document.querySelector('#denied').remove()");

  console.log("stage: foreign lock");
  // Lock held by an unrelated DOM element must survive an Incular None.
  await evaluate(`document.querySelector("#outside").onclick=()=>document.querySelector("#outside").requestPointerLock()`);
  await send("Input.dispatchMouseEvent",{type:"mousePressed",x:680,y:35,button:"left",buttons:1,clickCount:1},sessionId);
  await send("Input.dispatchMouseEvent",{type:"mouseReleased",x:680,y:35,button:"left",buttons:0,clickCount:1},sessionId);
  await waitFor(async()=>await evaluate("document.pointerLockElement===document.querySelector('#outside')"),Boolean,"foreign element lock",8000);
  before=result(await evaluate("trace()")).length;
  await evaluate("unlock()");
  await awaitResult(before,"None",true);
  assert.equal(await evaluate("document.pointerLockElement===document.querySelector('#outside')"),true);
  await evaluate("document.exitPointerLock()");
  await waitFor(async()=>await evaluate("document.pointerLockElement===null"),Boolean,"foreign released",8000);
  await delay(150);
  before=result(await evaluate("trace()")).length;
  console.log("stage: trusted click");
  await trustedClick();
  await waitLock(true);
  console.log("  DOM lock confirmed");
  await awaitResult(before,"Locked",true);
  console.log("  operation success");
  // Test the touch path at the end of the repeated lock sequence so no
  // browser touch-to-mouse compatibility suppression affects the next click.
  console.log("stage: touch sequence");
  let nativeCount=relative(await evaluate("trace()")).length;
  await synthetic(32,41,"pen");
  const lockedTouch=await touchSequence(29);
  assert.ok(lockedTouch.includes("down"),JSON.stringify(lockedTouch));
  assert.ok(lockedTouch.includes("up"),JSON.stringify(lockedTouch));
  assert.equal(relative(await evaluate("trace()")).length,nativeCount);
  before=result(await evaluate("trace()")).length;
  await evaluate("unlock()");
  await waitLock(false);
  await awaitResult(before,"None",true);
  const baselineTouch=await touchSequence(28);
  assert.deepEqual(lockedTouch,baselineTouch);

  async function freshFrame(id) {
    await evaluate(`(() => {
      const frame=document.createElement("iframe");frame.id="${id}";
      frame.style="position:fixed;left:0;top:0;width:700px;height:520px;z-index:10;border:0";
      frame.src="/";document.body.append(frame);
    })()`);
    await waitFor(async()=>await evaluate(`!!document.querySelector('#${id}').contentWindow.ready`),Boolean,"fresh frame app",60000);
  }
  async function frameClick(id) {
    await evaluate(`document.querySelector('#${id}').contentWindow.arm_lock()`);
    await send("Input.dispatchMouseEvent",{type:"mousePressed",x:180,y:160,button:"left",buttons:1,clickCount:1},sessionId);
    await send("Input.dispatchMouseEvent",{type:"mouseReleased",x:180,y:160,button:"left",buttons:0,clickCount:1},sessionId);
  }
  console.log("stage: last-window close");
  await freshFrame("closing");
  await frameClick("closing");
  await waitFor(async()=>await evaluate("document.querySelector('#closing').contentDocument.pointerLockElement !== null"),Boolean,"closing window locked",8000);
  await evaluate("document.querySelector('#closing').contentWindow.close_window()");
  await waitFor(async()=>await evaluate("document.querySelector('#closing').contentDocument.pointerLockElement === null"),Boolean,"closing window released",8000);
  await evaluate("document.querySelector('#closing').remove()");

  // A legacy void-returning API: delay an actual native request and
  // deliberately discard its Promise. Cancellation must not grant motion.
  async function configureDelayed(id) {
    await freshFrame(id);
    await evaluate(`(() => {
      const f=document.querySelector("#${id}"), d=f.contentDocument, w=f.contentWindow;
      const c=d.querySelector("#app"), native=c.requestPointerLock.bind(c);
      w.late={called:false,grants:0,releases:0,errors:0};
      d.addEventListener("pointerlockchange",()=>{if(d.pointerLockElement===c) w.late.grants++;else w.late.releases++;});
      d.addEventListener("pointerlockerror",()=>w.late.errors++);
      c.requestPointerLock=()=>{w.late.called=true;w.setTimeout(()=>{try { const p=native(); p?.catch(()=>w.late.errors++); }catch{w.late.errors++;}},500);};
    })()`);
    await frameClick(id);
    await waitFor(async()=>await evaluate(`document.querySelector('#${id}').contentWindow.late.called`),Boolean,"legacy request queued",8000);
  }
  async function waitLate(id) {
    const late=await waitFor(async()=>await evaluate(`(() => {
      const f=document.querySelector("#${id}"),w=f.contentWindow;
      return {...w.late,locked:!!f.contentDocument.pointerLockElement};
    })()`),v=>!v.locked && (v.grants>0&&v.releases>0||v.errors>0),"late grant released/denied",10000);
    assert.equal(late.locked,false);
    assert.equal(relative(await evaluate(`document.querySelector('#${id}').contentWindow.trace()`)).length,0);
    console.log("late native outcome",JSON.stringify(late));
    return late;
  }
  console.log("stage: delayed legacy grant after explicit cancel");
  await configureDelayed("late");
  await evaluate("document.querySelector('#late').contentWindow.unlock()");
  const late=await waitLate("late");
  // This page remains focused and activated, so Chromium should actually
  // grant the delayed request before the cancelled registration releases it.
  assert.ok(late.grants>0 && late.releases>0,JSON.stringify(late));
  await evaluate("document.querySelector('#late').remove()");
  console.log("stage: delayed legacy grant after close");
  await configureDelayed("lateClose");
  await evaluate("document.querySelector('#lateClose').contentWindow.close_window()");
  await waitLate("lateClose");
  await evaluate("document.querySelector('#lateClose').remove()");
  console.log("PASS actual Chromium Pointer Lock: trusted activation, denied non-gesture, relative only, pen/touch excluded, external unlock, Escape, focus loss, re-lock, explicit release, actual sandbox denial, foreign-lock isolation, last-window close, delayed legacy grant cleanup",JSON.stringify(await evaluate("trace()")));
} catch (error) {
  console.error(error, "\nBrowser console:\n" + consoleLog.join("\n"), "\nChrome stderr:\n" + chromeLog.join(""));
  process.exitCode = 1;
} finally {
  browser.kill();
  server.close();
}
