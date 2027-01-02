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
  ["/browser_pen.js", ["browser_pen.js", "text/javascript"]],
  ["/browser_pen_bg.wasm", ["browser_pen_bg.wasm", "application/wasm"]],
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

  const near=(a,b,label,e=0.002)=>{if(Math.abs(a-b)>e)throw Error(label+": "+a+" != "+b);};
  let count=0;
  async function pen(type, props={}, coalesced=null) {
    await evaluate(`(() => {
      const canvas=document.querySelector('#app');
      const p=${JSON.stringify(props)};
      const event=new PointerEvent("${type}", {bubbles:true,cancelable:true,
        pointerType:"pen",pointerId:42,clientX:137.25,clientY:129.5,
        pressure:0,tiltX:0,tiltY:0,button:-1,buttons:0,...p});
      // Use floating-point target offsets, as Winit does.
      Object.defineProperties(event,{offsetX:{value:p.x??100.25},offsetY:{value:p.y??100.5}});
      const coalesced=${JSON.stringify(coalesced)};
      if(coalesced) Object.defineProperty(event,"getCoalescedEvents",{value:()=>coalesced.map(sample=>
        new PointerEvent("pointermove",{pointerType:"pen", pointerId:42,...sample}))});
      canvas.dispatchEvent(event);
      return event.defaultPrevented;
    })()`);
    await delay(65);
    const all=await evaluate("trace()");
    const fresh=all.slice(count);count=all.length;
    return fresh;
  }
  const phases=(rows,expected)=>assert.deepEqual(rows.map(r=>r.phase),expected,JSON.stringify(rows));
  let rows=await pen("pointerover",{buttons:1,button:0,pressure:.8});
  phases(rows,[]);
  rows=await pen("pointermove",{buttons:1,button:-1,pressure:.9});
  phases(rows,[]);
  rows=await pen("pointermove",{tiltX:-30,tiltY:15,pressure:0,buttons:2});
  phases(rows,["Move"]);
  assert.equal(rows[0].kind,"Stylus");assert.equal(rows[0].buttons,0);assert.equal(rows[0].barrel,true);
  const first=rows[0].pointer;near(rows[0].tilt,-Math.PI/6,"signed max tilt");near(rows[0].x,100.25,"DPR x");near(rows[0].y,100.5,"DPR y");
  rows=await pen("pointerdown",{buttons:1,button:0,pressure:0.6,tiltX:20,tiltY:40});
  phases(rows,["Down"]);assert.equal(rows[0].pointer,first);assert.equal(rows[0].buttons,1);
  near(rows[0].pressure,.6,"pressure");near(rows[0].raw,.6,"raw");near(rows[0].tilt,40*Math.PI/180,"tilt");
  near(rows[0].altitude,Math.atan2(1,Math.hypot(Math.tan(20*Math.PI/180),Math.tan(40*Math.PI/180))),"altitude");
  rows=await pen("pointermove",{buttons:3,button:2,pressure:.75,tiltX:10,tiltY:-15,x:110.25,y:110.5});
  phases(rows,["Move"]);assert.equal(rows[0].buttons,3);assert.equal(rows[0].barrel,true);assert.equal(rows[0].pointer,first);
  rows=await pen("pointermove",{buttons:1,pressure:.8,x:120.25,y:120.5,clientX:157.25,clientY:149.5},[
    {buttons:1,pressure:.7,tiltX:12,tiltY:4,clientX:152.25,clientY:145.5},
    {buttons:1,pressure:.8,tiltX:14,tiltY:5,clientX:157.25,clientY:149.5}]);
  phases(rows,["Move","Move"]);near(rows[0].x,115.25,"coalesced x");near(rows[0].y,116.5,"coalesced y");near(rows[1].pressure,.8,"coalesced pressure");
  rows=await pen("pointerup",{button:0,buttons:0,pressure:0});phases(rows,["Up"]);assert.equal(rows[0].pointer,first);
  rows=await pen("lostpointercapture",{});phases(rows,[]);
  rows=await pen("pointerdown",{button:5,buttons:32,pressure:.5});
  phases(rows,["Down"]);assert.equal(rows[0].kind,"InvertedStylus");assert.notEqual(rows[0].pointer,first);assert.equal(rows[0].buttons,1);
  const eraser=rows[0].pointer;
  rows=await pen("pointermove",{buttons:1,button:0,pressure:.7});
  phases(rows,["Cancel","Down"]);assert.equal(rows[0].pointer,eraser);assert.equal(rows[1].kind,"Stylus");assert.notEqual(rows[1].pointer,eraser);
  const next=rows[1].pointer;
  rows=await pen("pointercancel",{buttons:0});phases(rows,["Cancel"]);assert.equal(rows[0].pointer,next);
  rows=await pen("pointerdown",{button:0,buttons:1,pressure:.5});phases(rows,["Down"]);
  await evaluate("document.querySelector('#outside').focus()");
  await delay(100);
  let all=await evaluate("trace()");
  phases(all.slice(count),["Cancel"]);count=all.length;
  rows=await pen("pointermove",{buttons:1,pressure:.7});phases(rows,[]);
  rows=await pen("pointerup",{buttons:0,button:0});phases(rows,["Move"]);
  // Genuine mouse and touch use the original Winit path, without pen metadata.
  async function ordinary(kind,id, type,button,buttons,pressure){
    await evaluate(`document.querySelector('#app').dispatchEvent(new PointerEvent("${type}",{pointerType:"${kind}",pointerId:${id},button:${button},buttons:${buttons},pressure:${pressure},clientX:180,clientY:180,bubbles:true,cancelable:true}))`);
    await delay(65);
  }
  await ordinary("mouse",1,"pointerdown",0,1,.5);await ordinary("mouse",1,"pointerup",0,0,0);
  await ordinary("touch",19,"pointerdown",0,1,.4);await ordinary("touch",19,"pointerup",0,0,0);
  all=await evaluate("trace()");
  const ordinaryRows=all.slice(count);
  assert.equal(ordinaryRows.filter(r=>r.kind==="Mouse"&&r.phase==="Down").length,1);
  assert.equal(ordinaryRows.filter(r=>r.kind==="Mouse"&&r.phase==="Up").length,1);
  assert.equal(ordinaryRows.filter(r=>r.kind==="Touch"&&r.phase==="Down").length,1);
  assert.equal(ordinaryRows.filter(r=>r.kind==="Touch"&&r.phase==="Up").length,1);
  assert.ok(ordinaryRows.every(r=>r.barrel===null));
  near(ordinaryRows.find(r=>r.kind==="Touch"&&r.phase==="Down").pressure,.4,"ordinary touch pressure");
  console.log("PASS actual Chromium canvas pen routing, DPR 1.25, hover/barrel, pressure+tilt, coalesced samples, eraser flip/cancel, focus reset, mouse/touch unchanged", JSON.stringify(all));
} catch (error) {
  console.error(error, "\nBrowser console:\n" + consoleLog.join("\n"), "\nChrome stderr:\n" + chromeLog.join(""));
  process.exitCode = 1;
} finally {
  browser.kill();
  server.close();
}
