// The size budget of the program: ClipIt promises a binary under 15 MB, and
// a build that breaks the promise fails instead of being released.
//
//   node scripts/check-size.mjs <file> [<megabytes>]

import { statSync } from "node:fs";

const MEGABYTE = 1024 * 1024;
/** The largest program ClipIt may be, in megabytes. */
const BUDGET = 15;

const [file, limitText] = process.argv.slice(2);
if (!file) {
  console.error("Usage: node scripts/check-size.mjs <file> [<megabytes>]");
  process.exit(2);
}
const limit = limitText === undefined ? BUDGET : Number(limitText);
if (!Number.isFinite(limit) || limit <= 0) {
  console.error(`Not a size in megabytes: ${limitText}`);
  process.exit(2);
}

let bytes;
try {
  bytes = statSync(file).size;
} catch (error) {
  console.error(`${file}: ${error.message}`);
  process.exit(1);
}
const megabytes = (bytes / MEGABYTE).toFixed(2);
if (bytes > limit * MEGABYTE) {
  console.error(`${file} is ${megabytes} MB: over the budget of ${limit} MB.`);
  process.exit(1);
}
console.log(`${file} is ${megabytes} MB, within the budget of ${limit} MB.`);
