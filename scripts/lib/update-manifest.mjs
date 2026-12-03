// The description of an update that installed copies of ClipIt read: the
// version, and for every system the address of its package and the signature
// of that package. Kept apart from the program that writes the file, so the
// rules can be tested.

/** A pattern of a package name and the updater keys the package answers for. */
const PACKAGES = [
  { pattern: /_x64-setup\.exe$/, keys: ["windows-x86_64", "windows-x86_64-nsis"] },
  { pattern: /_arm64-setup\.exe$/, keys: ["windows-aarch64", "windows-aarch64-nsis"] },
  { pattern: /_darwin-aarch64\.app\.tar\.gz$/, keys: ["darwin-aarch64"] },
  { pattern: /_darwin-x86_64\.app\.tar\.gz$/, keys: ["darwin-x86_64"] },
];

/**
 * The platforms of a manifest. `names` are the files of a release,
 * `signatureOf` reads the text of a `.sig` file, `base` is the address the
 * files are downloaded from. Every system must have exactly one signed
 * package: a release that would leave one of them without updates is refused.
 */
export function platformsOf(names, signatureOf, base) {
  const platforms = {};
  const problems = [];
  for (const { pattern, keys } of PACKAGES) {
    const found = names.filter((name) => pattern.test(name));
    if (found.length !== 1) {
      problems.push(`${found.length} packages match ${pattern}, expected exactly one`);
      continue;
    }
    const [name] = found;
    if (!names.includes(`${name}.sig`)) {
      problems.push(`${name} has no signature`);
      continue;
    }
    const signature = signatureOf(`${name}.sig`).trim();
    if (signature === "") {
      problems.push(`the signature of ${name} is empty`);
      continue;
    }
    for (const key of keys) {
      platforms[key] = { signature, url: `${base}/${name}` };
    }
  }
  if (problems.length > 0) {
    throw new Error(problems.join("\n"));
  }
  return platforms;
}

/** The whole manifest of the release `tag` of `repository` ("owner/name"). */
export function manifestOf(names, signatureOf, tag, repository, now = new Date()) {
  if (!/^v\d+\.\d+\.\d+/.test(tag)) {
    throw new Error(`Not a release tag: ${tag}`);
  }
  const site = `https://github.com/${repository}/releases`;
  return {
    version: tag.slice(1),
    notes: `${site}/tag/${tag}`,
    pub_date: now.toISOString().replace(/\.\d+Z$/, "Z"),
    platforms: platformsOf(names, signatureOf, `${site}/download/${tag}`),
  };
}

/** A version as numbers and words, so `1.10.0` is newer than `1.9.0` and `1.0.0` than `1.0.0-beta.2`. */
function parts(version) {
  const [core, suffix] = version.split("-", 2);
  return {
    core: core.split(".").map(Number),
    suffix: suffix === undefined ? null : suffix.split(".").map((piece) => (/^\d+$/.test(piece) ? Number(piece) : piece)),
  };
}

/** Whether version `a` is newer than version `b`, by the rules of semantic versioning. */
export function isNewer(a, b) {
  const left = parts(a);
  const right = parts(b);
  for (let index = 0; index < Math.max(left.core.length, right.core.length); index += 1) {
    const difference = (left.core[index] ?? 0) - (right.core[index] ?? 0);
    if (difference !== 0) {
      return difference > 0;
    }
  }
  // A version without a suffix is the release the suffixed ones lead to.
  if (left.suffix === null || right.suffix === null) {
    return left.suffix === null && right.suffix !== null;
  }
  for (let index = 0; index < Math.max(left.suffix.length, right.suffix.length); index += 1) {
    const one = left.suffix[index];
    const other = right.suffix[index];
    if (one === other) {
      continue;
    }
    if (one === undefined || other === undefined) {
      return other === undefined;
    }
    if (typeof one === "number" && typeof other === "number") {
      return one > other;
    }
    // Numbers sort before words.
    if (typeof one !== typeof other) {
      return typeof one === "string";
    }
    return one > other;
  }
  return false;
}
