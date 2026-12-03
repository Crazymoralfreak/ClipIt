// The size budget of the program: a build that grows over it fails instead
// of being released.
//
// The plan asked for 15 MB. The program is about 20 MB because the release
// profile keeps `panic = "unwind"`: a failure while one entry is handled is
// caught and the program goes on. The tables for unwinding cost about 5 MB
// on Windows, and the budget was raised to keep that behaviour.
//
//   node scripts/check-size.mjs <file> [<megabytes>]

import { statSync } from "node:fs";

const MEGABYTE = 1024 * 1024;
/** The largest program ClipIt may be, in megabytes. */
const BUDGET = 21;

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
