import json, time, sys
from pathlib import Path
import web_smoke
server, port = web_smoke.serve(Path("site"))
origin = f"http://127.0.0.1:{port}"
def ev(c, s, e):
    a = c.call("Runtime.evaluate", {"expression": e, "awaitPromise": True, "returnByValue": True, "userGesture": True}, session=s)
    return a.get("exceptionDetails", {}).get("exception", {}).get("description") or a["result"].get("value")
def attempt(name, work):
    try: print(f"## {name}: {json.dumps(work())}", flush=True)
    except Exception as error: print(f"## {name}: FAILED {error}", flush=True)
with web_smoke.Chrome(web_smoke.find_browser(), headed="--headed" in sys.argv, software=True) as c:
    print(c.call("Browser.getVersion")["product"])
    def page():
        t = c.call("Target.createTarget", {"url": origin + "/index.html"})["targetId"]
        s = c.call("Target.attachToTarget", {"targetId": t, "flatten": True})["sessionId"]
        time.sleep(2)
        return t, s
    for permission in ("backgroundSync", "periodicBackgroundSync"):
        attempt("grant " + permission, lambda: c.call("Browser.grantPermissions", {"origin": origin, "permissions": ["backgroundSync"] if permission == "backgroundSync" else ["backgroundSync", "periodicBackgroundSync"]}))
    t, s = page()
    attempt("page", lambda: ev(c, s, "Promise.all([window.ready, pageValue])"))
    attempt("permission", lambda: ev(c, s, "navigator.permissions.query({name:'periodic-background-sync'}).then(p => p.state)"))
    attempt("sync.register", lambda: ev(c, s, "registration.sync.register('online').then(() => 'registered')"))
    attempt("periodicSync.register", lambda: ev(c, s, "registration.periodicSync.register('often', {minInterval: 12*3600*1000}).then(() => registration.periodicSync.getTags())"))
    time.sleep(6)
    attempt("log after sync while online", lambda: ev(c, s, "trialLog()"))
    c.events.clear()
    c.call("ServiceWorker.enable", session=s); time.sleep(1); ev(c, s, "1")
    ids = [r for e in c.events if e.get("method") == "ServiceWorker.workerRegistrationUpdated" for r in e["params"]["registrations"]]
    print("registrations", ids)
    ident = ids[-1]["registrationId"] if ids else "0"
    # A page of another address of the origin drives the worker, so no page of the app is open.
    c.call("Target.closeTarget", {"targetId": t})
    t2 = c.call("Target.createTarget", {"url": origin + "/snippets/"})["targetId"]
    s2 = c.call("Target.attachToTarget", {"targetId": t2, "flatten": True})["sessionId"]
    time.sleep(1); c.call("ServiceWorker.enable", session=s2)
    attempt("stop all workers", lambda: c.call("ServiceWorker.stopAllWorkers", session=s2))
    attempt("dispatchSyncEvent", lambda: c.call("ServiceWorker.dispatchSyncEvent", {"origin": origin, "registrationId": ident, "tag": "closed", "lastChance": False}, session=s2))
    attempt("dispatchPeriodicSyncEvent", lambda: c.call("ServiceWorker.dispatchPeriodicSyncEvent", {"origin": origin, "registrationId": ident, "tag": "often"}, session=s2))
    time.sleep(5)
    c.call("Target.closeTarget", {"targetId": t2})
    t, s = page()
    attempt("log after closed page", lambda: ev(c, s, "trialLog()"))
    attempt("emulate offline (browser)", lambda: c.call("Network.enable", session=s) and None)
    attempt("offline", lambda: c.call("Network.emulateNetworkConditions", {"offline": True, "latency": 0, "downloadThroughput": -1, "uploadThroughput": -1}, session=s))
    attempt("onLine", lambda: ev(c, s, "navigator.onLine"))
    attempt("sync.register offline", lambda: ev(c, s, "registration.sync.register('offline').then(() => registration.sync.getTags())"))
    time.sleep(4)
    attempt("log offline", lambda: ev(c, s, "trialLog().then(l => l.map(e => e.tag))"))
    attempt("tags", lambda: ev(c, s, "registration.sync.getTags()"))
server.shutdown()
