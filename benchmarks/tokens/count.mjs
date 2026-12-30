// Counts the tokens of each screen in Flutter and in Incular. See README.md.
import { readdirSync, readFileSync } from "node:fs";
import { getEncoding } from "js-tiktoken";

const encoding = getEncoding("o200k_base");
const root = new URL(".", import.meta.url);
const count = (file) =>
  encoding.encode(readFileSync(new URL(file, root), "utf8"), [], []).length;

const totals = [0, 0];
console.log("| Screen | Flutter | Incular |\n| --- | ---: | ---: |");
for (const file of readdirSync(new URL("incular/", root)).sort()) {
  const name = file.replace(/\.rs$/, "");
  const counts = [count(`flutter/${name}.dart`), count(`incular/${name}.rs`)];
  counts.forEach((tokens, index) => {
    totals[index] += tokens;
  });
  console.log(`| ${name} | ${counts.join(" | ")} |`);
}
console.log(`| Total | ${totals.join(" | ")} |`);
