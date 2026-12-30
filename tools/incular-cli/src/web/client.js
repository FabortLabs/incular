// `cargo incular` adds this script to the pages it serves, never to the files
// it builds. It shows the page's console in the terminal and, under `hot-run`,
// reloads the page after a build.
(() => {
  const { build, reload, hold } = __OPTIONS__;
  const queue = [];
  let sending = false;

  const text = (value) => {
    if (typeof value === "string") return value;
    if (value instanceof Error) {
      // Chrome's stack starts with the message; other browsers leave it out.
      const stack = value.stack ?? "";
      return stack.includes(value.message) ? stack : `${value}\n${stack}`;
    }
    try {
      return JSON.stringify(value) ?? String(value);
    } catch {
      return String(value);
    }
  };
  const send = async () => {
    if (sending) return;
    sending = true;
    // One request at a time keeps the lines in order.
    while (queue.length) {
      const body = queue.splice(0).join("\x1e");
      await fetch("/.incular/log", { method: "POST", body }).catch(() => {});
    }
    sending = false;
  };
  const report = (kind, values) => {
    queue.push(`${kind}\x1f${values.map(text).join(" ").replace(/[\x1e\x1f]/g, " ")}`);
    send();
  };

  for (const kind of ["debug", "log", "info", "warn", "error"]) {
    const show = console[kind].bind(console);
    console[kind] = (...values) => {
      show(...values);
      // `console.log("%c…", style)` colors text in the browser.
      const styles = typeof values[0] === "string" ? values[0].split("%c").length - 1 : 0;
      report(kind, styles ? [values[0].replaceAll("%c", ""), ...values.slice(1 + styles)] : values);
    };
  }
  addEventListener("error", (event) => {
    if (event.message) report("uncaught", [event.error ?? event.message]);
  });
  addEventListener("unhandledrejection", (event) => report("uncaught", [event.reason]));
  // `incular_web::FIRST_FRAME_EVENT`
  addEventListener("flutter-first-frame", () => report("ready", []), { once: true });

  if (hold) {
    // Headless Chrome takes its picture on the page's load event, which waits
    // for this image. The server answers when it is time.
    new Image().src = "/.incular/hold";
  }
  if (reload) {
    const check = async () => {
      const latest = await fetch("/.incular/build")
        .then((response) => response.text())
        .catch(() => build);
      if (latest === build) setTimeout(check, 500);
      else location.reload();
    };
    setTimeout(check, 500);
  }
})();
