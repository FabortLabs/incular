"""Check background tasks in headless Chrome, with the `background` example.

Runs a task from the page while it is open, then closes the page and has the
browser start the app in its service worker, as it does when the network comes
back (Background Sync) and now and then for an installed app (Periodic
Background Sync). A test cannot wait for either, so DevTools sends the events.

    python scripts/web-smoke.py --examples background --out target/web-smoke
    python scripts/web-background.py target/web-smoke/background
"""
import argparse
import importlib.util
from pathlib import Path


def load(name):
    spec = importlib.util.spec_from_file_location(name.replace("-", "_"), Path(__file__).with_name(f"{name}.py"))
    module = importlib.util.module_from_spec(spec)
    spec.loader.exec_module(module)
    return module


notifications = load("web-notifications")
web_smoke, Page = notifications.web_smoke, notifications.Page
attach, evaluate, wait = notifications.attach, notifications.evaluate, notifications.wait

# Reads the record of the task `sync`, after changing it with `edit`.
RECORD = """
new Promise((resolve, reject) => {
  const opening = indexedDB.open(new URL("/incular-background", location.href).href);
  opening.onerror = () => reject(opening.error);
  opening.onsuccess = () => {
    const db = opening.result;
    const tasks = db.transaction("tasks", "readwrite").objectStore("tasks");
    const reading = tasks.get("sync");
    reading.onerror = () => reject(reading.error);
    reading.onsuccess = () => {
      const record = JSON.parse(reading.result);
      (record => { %s })(record);
      tasks.put(JSON.stringify(record), "sync").onsuccess = () => { db.close(); resolve(record); };
    };
  };
})
"""


def main():
    parser = argparse.ArgumentParser(description=__doc__.splitlines()[0])
    parser.add_argument("page", help="directory that web-smoke.py built the example to")
    parser.add_argument("--browser", help="path to Chrome, Chromium or Edge")
    args = parser.parse_args()

    server, port = web_smoke.serve(Path(args.page))
    origin = f"http://127.0.0.1:{port}"
    with web_smoke.Chrome(args.browser or web_smoke.find_browser(), headed=False, software=True) as chrome:
        chrome.call("Browser.grantPermissions",
                    {"origin": origin, "permissions": ["backgroundSync", "periodicBackgroundSync"]})
        page = Page(chrome, f"{origin}/index.html")
        page.find("Not synced yet.")
        page.click("Sync now")
        page.find("Synced once.")
        page.click("In 10 seconds")
        page.find("Synced 2 times.")
        print("The open page runs a task, and one that is scheduled.")

        TAGS = "navigator.serviceWorker.getRegistration('/').then(it => it?.periodicSync?.getTags())"
        wait("the page asks for no periodic sync",
             lambda: evaluate(chrome, page.session, TAGS) == ["incular"])
        page.close()

        # Not a page of the app, but one of its origin, which DevTools needs.
        other = chrome.call("Target.createTarget", {"url": f"{origin}/snippets/"})["targetId"]
        session = attach(chrome, other)
        chrome.events.clear()
        chrome.call("ServiceWorker.enable", session=session)

        def registration():
            evaluate(chrome, session, "1")
            for event in chrome.events:
                if event.get("method") == "ServiceWorker.workerRegistrationUpdated":
                    for one in event["params"]["registrations"]:
                        if one["scopeURL"] == f"{origin}/":
                            return one["registrationId"]
            return None

        worker = {"origin": origin, "registrationId": wait("the worker is not registered", registration),
                  "tag": "incular"}
        for event, more in (("dispatchSyncEvent", {"lastChance": False}), ("dispatchPeriodicSyncEvent", {})):
            chrome.call("ServiceWorker.stopAllWorkers", session=session)
            evaluate(chrome, session, RECORD % "record.due = 0;")
            chrome.call(f"ServiceWorker.{event}", {**worker, **more}, session=session)
            # During a run, the record counts it as one that failed.
            def has_run():
                record = evaluate(chrome, session, RECORD % "")
                return record["due"] > 0 and record["failures"] == 0

            wait(f"{event} does not run the task to its end", has_run)
            print(f"{event} runs the task without a page.")

        page = Page(chrome, f"{origin}/index.html")
        page.find("Not synced yet.")
        print("The page opens again.")
    server.shutdown()


if __name__ == "__main__":
    main()
