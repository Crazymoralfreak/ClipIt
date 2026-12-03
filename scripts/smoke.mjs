// Starts what was built and looks at what it answers, so a release that does
// not even start is caught before it is published.
//
//   node scripts/smoke.mjs --program <ClipIt>         the window program, run as a command line
//   node scripts/smoke.mjs --cli <clipit-cli>         the command line program
//   node scripts/smoke.mjs --portable <folder>        a portable copy: both programs and the marker
//
// The options can be combined. Every run works on a data folder of its own,
// except the portable copy, which must choose the folder beside itself.

import { spawnSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const root = join(dirname(fileURLToPath(import.meta.url)), "..");
const version = JSON.parse(readFileSync(join(root, "package.json"), "utf8")).version;
const config = JSON.parse(readFileSync(join(root, "src-tauri", "tauri.conf.json"), "utf8"));
const windows = process.platform === "win32";
const TIMEOUT_MS = 60_000;

function option(name) {
  const at = process.argv.indexOf(name);
  return at < 0 ? undefined : process.argv[at + 1];
}

function fail(message) {
  console.error(message);
  process.exit(1);
}

/** Runs a program and returns what it printed; anything but success ends the check. */
function run(program, args, dataDir) {
  if (!existsSync(program)) {
    fail(`${program} does not exist.`);
  }
  const env = { ...process.env };
  if (dataDir === undefined) {
    delete env.CLIPIT_DATA_DIR;
  } else {
    env.CLIPIT_DATA_DIR = dataDir;
  }
  const result = spawnSync(program, args, { encoding: "utf8", env, timeout: TIMEOUT_MS });
  if (result.error) {
    fail(`${program} ${args.join(" ")}: ${result.error.message}`);
  }
  if (result.status !== 0) {
    fail(`${program} ${args.join(" ")} ended with code ${result.status}:\n${result.stdout}${result.stderr}`);
  }
  return result.stdout;
}

function json(program, args, dataDir) {
  const text = run(program, args, dataDir);
  try {
    return JSON.parse(text);
  } catch {
    return fail(`${program} ${args.join(" ")} did not print JSON:\n${text}`);
  }
}

/** The same folder, however the system spells it. */
function sameFolder(a, b) {
  const clean = (path) => (existsSync(path) ? realpathSync(path) : path).replace(/[\\/]+$/, "");
  return windows ? clean(a).toLowerCase() === clean(b).toLowerCase() : clean(a) === clean(b);
}

/** The commands every build answers, on a data folder of the check's own. */
function checkCommands(program) {
  const dataDir = mkdtempSync(join(tmpdir(), "clipit-smoke-"));
  try {
    const plain = run(program, ["version"], dataDir);
    if (plain.trim() !== `ClipIt ${version}`) {
      fail(`${program} version printed "${plain.trim()}", expected "ClipIt ${version}".`);
    }
    const told = json(program, ["version", "--json"], dataDir);
    if (told.version !== version) {
      fail(`${program} is version ${told.version}, expected ${version}.`);
    }
    const paths = json(program, ["paths", "--json"], dataDir);
    if (!sameFolder(paths.dataDir, dataDir) || paths.portable !== false) {
      fail(`${program} did not take the data folder it was given:\n${JSON.stringify(paths, null, 2)}`);
    }
    console.log(`${program}: version ${version}, data in the folder it was given.`);
  } finally {
    rmSync(dataDir, { recursive: true, force: true });
  }
}

const program = option("--program");
const cli = option("--cli");
const portable = option("--portable");
if (!program && !cli && !portable) {
  fail("Usage: node scripts/smoke.mjs [--program <file>] [--cli <file>] [--portable <folder>]");
}

if (program) {
  checkCommands(program);
}
if (cli) {
  checkCommands(cli);
}
if (portable) {
  const suffix = windows ? ".exe" : "";
  const window = join(portable, `${config.mainBinaryName}${suffix}`);
  const commandLine = join(portable, `clipit-cli${suffix}`);
  for (const file of [window, commandLine, join(portable, "portable"), join(portable, "LICENSE.txt")]) {
    if (!existsSync(file)) {
      fail(`The portable copy has no ${file}.`);
    }
  }
  checkCommands(window);
  checkCommands(commandLine);
  // Without a folder named from outside, a portable copy keeps its data beside itself.
  for (const file of [window, commandLine]) {
    const paths = json(file, ["paths", "--json"], undefined);
    if (paths.portable !== true || !sameFolder(paths.dataDir, join(portable, "data"))) {
      fail(`${file} is not portable:\n${JSON.stringify(paths, null, 2)}`);
    }
  }
  console.log(`${portable}: a portable copy, data in its own "data" folder.`);
}
