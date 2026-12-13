// Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later.
// Prints the CHANGELOG.md text for a version (default: the one in package.json).
// The release workflow uses it as the release text, which also goes into
// latest.json as the "What's new" text the app shows before updating.
// `npm version` runs it too, so a release can't be tagged without notes.
import { readFileSync } from "node:fs";

const version = (process.argv[2] ?? JSON.parse(readFileSync("package.json", "utf8")).version).replace(/^v/, "");
const lines = readFileSync("CHANGELOG.md", "utf8").split("\n");
const start = lines.findIndex((l) => l.trim() === `## ${version}`);
if (start < 0) {
  console.error(`CHANGELOG.md has no "## ${version}" section. Rename "## Unreleased" to "## ${version}" first.`);
  process.exit(1);
}
const end = lines.findIndex((l, i) => i > start && l.startsWith("## "));
const notes = lines.slice(start + 1, end < 0 ? undefined : end).join("\n").trim();
if (!notes) {
  console.error(`The "## ${version}" section in CHANGELOG.md is empty.`);
  process.exit(1);
}
console.log(notes);
