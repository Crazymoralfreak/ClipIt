// Prints the description of a release: the section of the version in
// CHANGELOG.md. A version without a section fails, so a release cannot go
// out with nothing said about it.
//
//   node scripts/release-notes.mjs             the version of package.json
//   node scripts/release-notes.mjs 1.2.0       this version

import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { sectionOf } from "./lib/changelog.mjs";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const version =
  process.argv[2]?.replace(/^v/, "") ?? JSON.parse(readFileSync(join(root, "package.json"), "utf8")).version;

const problems = [];
let notes = "";
// Both files are shown inside the application; the English one goes to GitHub.
for (const file of ["CHANGELOG.md", "CHANGELOG.ru.md"]) {
  const section = sectionOf(readFileSync(join(root, file), "utf8"), version);
  if (section === "") {
    problems.push(`${file} has no section for version ${version}.`);
  } else if (file === "CHANGELOG.md") {
    notes = section;
  }
}
if (problems.length > 0) {
  console.error(problems.join("\n"));
  process.exit(1);
}
console.log(notes);
