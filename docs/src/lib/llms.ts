import { llms } from "fumadocs-core/source";
import { source } from "./source";

const base = import.meta.env.BASE_URL.replace(/\/$/, "");

/** Text as a coding agent reads it: without what only a browser uses.
 * `llms.txt` lists every page, so links between pages keep their words alone. */
const forAgents = (text: string) =>
  text
    .replaceAll(/<TypeTable\s+type="\{([\s\S]*?)\}"\s*\/>/g, typeTable)
    .replaceAll(/\[([^\]]*)\]\(\/docs[^)]*\)/g, "$1")
    .replaceAll("](/docs", `](${base}/docs`);

/** One line per property: "- `name`: `type` = `default`. Description". */
function typeTable(table: string, properties: string) {
  const plain = properties
    .replaceAll("&#x22;", '"')
    .replaceAll(/<\/?(?:a\b[^>]*)?>/g, "")
    .replaceAll("&lt;", "<")
    .replaceAll("&gt;", ">");
  const lines = [
    ...plain.matchAll(/^ {2}(\w+): \{\n([\s\S]*?)^ {2}\},?$/gm),
  ].map(([, name, fields]) => {
    const field = (key: string) =>
      new RegExp(`^ {4}${key}:\\s*(['"]?)([\\s\\S]*?)\\1,\\n`, "m")
        .exec(fields)?.[2]
        .trim();
    const value = field("default");
    return `- \`${name}\`: \`${field("type")}\`${value ? ` = \`${value}\`` : ""}. ${field("description")}`;
  });
  return lines.length > 0 ? lines.join("\n") : table;
}

export const docsLlms = llms(source, {
  renderPage: async (page) => `# ${page.data.title} (${base}${page.url})

${forAgents(await page.data.getText("processed"))}`,
});
