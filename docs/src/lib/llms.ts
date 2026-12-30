import { llms } from "fumadocs-core/source";
import { source } from "./source";

const base = import.meta.env.BASE_URL.replace(/\/$/, "");

/** Links between pages cost an agent more tokens than the words they are on.
 * `llms.txt` lists every page, so a page keeps the words alone. */
const withoutPageLinks = (text: string) =>
  text
    .replaceAll(/\[([^\]]*)\]\(\/docs[^)]*\)/g, "$1")
    .replaceAll(/<a className="underline" href="[^"]*">([^<]*)<\/a>/g, "$1")
    .replaceAll("](/docs", `](${base}/docs`);

export const docsLlms = llms(source, {
  renderPage: async (page) => `# ${page.data.title} (${base}${page.url})

${withoutPageLinks(await page.data.getText("processed"))}`,
});
