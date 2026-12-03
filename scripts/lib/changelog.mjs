// Reads CHANGELOG.md the way the release does: the section of one version
// becomes the description of its release on GitHub.

/**
 * The lines under the heading `## [<version>]` (with or without a date after
 * it) up to the next heading of that level, without the empty lines around
 * them. An empty string when the version has no section or the section is
 * empty.
 */
export function sectionOf(changelog, version) {
  const lines = [];
  let inside = false;
  for (const line of changelog.split(/\r?\n/)) {
    const heading = /^##\s+\[?([^\]\s]+)\]?/.exec(line);
    if (heading) {
      inside = heading[1] === version;
      continue;
    }
    if (inside) {
      lines.push(line);
    }
  }
  return lines.join("\n").trim();
}
