// Writes latest.json, the description of an update that installed copies of
// ClipIt read. The packages and their signatures are the files the release
// builds left in one folder; the system of each is told by its name:
//
//   ClipIt_<version>_x64-setup.exe(.sig)         Windows, x64
//   ClipIt_<version>_arm64-setup.exe(.sig)       Windows, ARM64
//   ClipIt_darwin-aarch64.app.tar.gz(.sig)       macOS, Apple Silicon
//   ClipIt_darwin-x86_64.app.tar.gz(.sig)        macOS, Intel
//
//   node scripts/make-update-manifest.mjs <folder> <tag> <owner/repository>
//       writes <folder>/latest.json
//   node scripts/make-update-manifest.mjs --newer <version> <latest.json>
//       prints "true" when <version> is newer than the one in the file

import { existsSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { isNewer, manifestOf } from "./lib/update-manifest.mjs";

const args = process.argv.slice(2);

if (args[0] === "--newer") {
  const [, version, file] = args;
  if (!version || !file) {
    console.error("Usage: node scripts/make-update-manifest.mjs --newer <version> <latest.json>");
    process.exit(2);
  }
  // No manifest yet: any version is newer than nothing.
  const offered = existsSync(file) ? JSON.parse(readFileSync(file, "utf8")).version : null;
  console.log(offered === null || isNewer(version, offered) ? "true" : "false");
  process.exit(0);
}

const [folder, tag, repository] = args;
if (!folder || !tag || !repository) {
  console.error("Usage: node scripts/make-update-manifest.mjs <folder> <tag> <owner/repository>");
  process.exit(2);
}
if (!existsSync(folder)) {
  console.error(`${folder} does not exist.`);
  process.exit(1);
}
try {
  const manifest = manifestOf(readdirSync(folder), (name) => readFileSync(join(folder, name), "utf8"), tag, repository);
  const text = `${JSON.stringify(manifest, null, 2)}\n`;
  writeFileSync(join(folder, "latest.json"), text);
  console.log(text);
} catch (error) {
  console.error(error.message);
  process.exit(1);
}
