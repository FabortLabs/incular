// Starts the example whose module is beside the page, and tells the page
// around it, if any, when the first frames are drawn.
const status = document.getElementById("status");
const frame = () => new Promise(requestAnimationFrame);
const embedded = window.parent !== window;

// The app focuses its canvas as it starts, which must not take the focus from
// the page around it.
const { focus } = HTMLElement.prototype;
if (embedded) HTMLElement.prototype.focus = () => {};

try {
  const { default: init } = await import(new URL("app.js", document.baseURI));
  await init();
  for (let drawn = 0; drawn < 4; drawn++) await frame();
  status.remove();
  HTMLElement.prototype.focus = focus;
  if (embedded) {
    window.parent.postMessage("incular:ready", window.location.origin);
  }
} catch (error) {
  console.error(error);
  status.textContent =
    "This app needs WebGPU or WebGL 2, which this browser does not offer.";
}
