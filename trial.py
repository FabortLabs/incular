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
    ident = next(r["registrationId"] for r in ids if r["scopeURL"].startswith(origin))
    def errors():
        out = [e["params"] for e in c.events if e.get("method") in ("ServiceWorker.workerErrorReported",)]
        vers = [[(v["runningStatus"], v["status"]) for v in e["params"]["versions"] if "127.0.0.1" in v["scriptURL"]] for e in c.events if e.get("method") == "ServiceWorker.workerVersionUpdated"]
        c.events.clear(); return {"errors": out, "versions": [v for v in vers if v]}
    def dispatch(session, kind, tag):
        method, more = ("dispatchSyncEvent", {"lastChance": False}) if kind == "sync" else ("dispatchPeriodicSyncEvent", {})
        return c.call("ServiceWorker." + method, {"origin": origin, "registrationId": ident, "tag": tag, **more}, session=session)
    tags = lambda s: ev(c, s, "trialLog().then(l => l.map(e => [e.kind, e.tag, e.pages, e.value]))")
    for kind in ("sync", "periodicsync"):
        attempt("open page " + kind, lambda: dispatch(s, kind, "open-" + kind)); time.sleep(3)
    attempt("log, page open", lambda: tags(s)); attempt("events", errors)
    ev(c, s, "registration.sync.register('closing')")
    c.call("Target.closeTarget", {"targetId": t})
    # driven from a page of the origin that is not the app's
    t2 = c.call("Target.createTarget", {"url": origin + "/snippets/"})["targetId"]
    s2 = c.call("Target.attachToTarget", {"targetId": t2, "flatten": True})["sessionId"]
    time.sleep(3); c.call("ServiceWorker.enable", session=s2); time.sleep(1)
    import_log = "import('/snippets/x/background.js').then(m => m.read()).then(l => l.map(e => [e.kind, e.tag, e.pages, e.value]))"
    attempt("log, closed", lambda: ev(c, s2, import_log)); attempt("events", errors)
    for name, stop, wait in (("running", False, 0), ("stopped", True, 2), ("just stopped", True, 0)):
        for kind in ("sync", "periodicsync"):
            if stop: c.call("ServiceWorker.stopAllWorkers", session=s2); time.sleep(wait)
            attempt(f"{name} {kind}", lambda: dispatch(s2, kind, f"{name}-{kind}")); time.sleep(4)
        attempt("log", lambda: ev(c, s2, import_log)); attempt("events", errors)
server.shutdown()
