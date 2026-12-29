// Takes the pictures of the apps on the landing page, which show until an app
// runs. Needs Playwright with Chromium, and a server of the built site:
// node scripts/app-pictures.mjs http://localhost:3000/incular/
import { writeFile } from "node:fs/promises";
import { createRequire } from "node:module";

const { chromium } = createRequire(import.meta.url)("playwright");
const site = process.argv[2] ?? "http://localhost:3000/incular/";

// The sizes of the windows' insides, in `src/styles/landing.css`.
const sizes = {
  issue_tracker: { wide: [1090, 650], narrow: [351, 504] },
  counter: { wide: [440, 300], narrow: [330, 225] },
};

async function take(app, shape, [width, height], colorScheme) {
  // A browser for each: one that has closed a few apps stops drawing them.
  const browser = await chromium.launch({
    args: [
      "--use-angle=swiftshader",
      "--enable-unsafe-swiftshader",
      // An emulated scale does not reach the size of the canvas.
      "--force-device-scale-factor=2",
      "--window-size=1200,900",
    ],
  });
  const context = await browser.newContext({ viewport: null, colorScheme });
  const page = await context.newPage();
  const url = new URL(`apps/${app}/index.html`, site).href;
  // In a frame, for its size, and so in a page of the same site.
  await page.goto(new URL("apps/app.css", site).href);
  await page.setContent(
    `<style>* { margin: 0; border: 0 }</style>
    <iframe src="${url}" width="${width}" height="${height}"></iframe>`,
  );
  const inside = page.frameLocator("iframe");
  await inside.locator("canvas").waitFor({ state: "attached" });
  await inside.locator("#status").waitFor({ state: "detached" });
  await page.waitForTimeout(1000);
  const png = await page.screenshot({ clip: { x: 0, y: 0, width, height } });
  // The browser is also what turns it into WebP.
  const webp = await page.evaluate(
    async (source) => {
      const image = new Image();
      image.src = source;
      await image.decode();
      const canvas = document.createElement("canvas");
      canvas.width = image.width;
      canvas.height = image.height;
      canvas.getContext("2d").drawImage(image, 0, 0);
      return canvas.toDataURL("image/webp", 0.8).split(",")[1];
    },
    `data:image/png;base64,${png.toString("base64")}`,
  );
  await writeFile(
    `public/apps/${app}/${shape}-${colorScheme}.webp`,
    Buffer.from(webp, "base64"),
  );
  await browser.close();
}

for (const [app, shapes] of Object.entries(sizes)) {
  for (const [shape, size] of Object.entries(shapes)) {
    for (const scheme of ["light", "dark"])
      await take(app, shape, size, scheme);
  }
}
