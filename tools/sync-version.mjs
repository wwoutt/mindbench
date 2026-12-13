// Mindbench. Copyright (C) 2026 wwoutt. GPL-3.0-or-later.
// Runs from `npm version <x.y.z>`: copies the new version from package.json to
// src-tauri/Cargo.toml and Cargo.lock. tauri.conf.json reads it from package.json.
import { readFileSync, writeFileSync } from "node:fs";

const { version } = JSON.parse(readFileSync("package.json", "utf8"));
const toml = "src-tauri/Cargo.toml";
writeFileSync(toml, readFileSync(toml, "utf8").replace(/^version = ".*"$/m, `version = "${version}"`));
const lock = "src-tauri/Cargo.lock";
writeFileSync(lock, readFileSync(lock, "utf8").replace(/(name = "mindbench"\nversion = )".*"/, `$1"${version}"`));
console.log(`version ${version} in Cargo.toml and Cargo.lock`);
