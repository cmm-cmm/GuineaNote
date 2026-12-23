#!/usr/bin/env node
// Launcher of the guinea-note npm package: runs the native `guinea` binary
// from the platform package npm installed (@cmm_cmm/guinea-note-<platform>-<arch>).
// The binary is the same file as in the GitHub Release archive.
//
// It also updates a global install: Windows cannot replace a running program,
// so `guinea` ends with exit code 86 ("Update now", or --update) and npm runs
// from here. Everything shown to the user comes from the binary (--npm-updated).
"use strict";
const { spawnSync } = require("node:child_process");
const fs = require("node:fs");
const path = require("node:path");

const PLATFORMS = {
  "win32-x64": { pkg: "@cmm_cmm/guinea-note-win32-x64", exe: "guinea.exe" },
  "linux-x64": { pkg: "@cmm_cmm/guinea-note-linux-x64", exe: "guinea" },
};
const key = `${process.platform}-${process.arch}`;
const target = PLATFORMS[key];
if (!target) {
  console.error(`guinea-note: no binary for ${key}; releases cover Windows x64 and Linux x64.`);
  console.error("Build from source: https://github.com/cmm-cmm/GuineaNote#build-from-source");
  process.exit(1);
}
const { version, optionalDependencies = {} } = require("../package.json");
if (!(target.pkg in optionalDependencies)) {
  console.error(`guinea-note: version ${version} has no binary for ${key}.`);
  console.error("Download the latest release built for it: https://github.com/cmm-cmm/GuineaNote/releases");
  process.exit(1);
}
let binary;
try {
  binary = path.join(path.dirname(require.resolve(`${target.pkg}/package.json`)), "bin", target.exe);
} catch {
  // npm skips the platform package when optional dependencies are omitted
  // (--omit=optional) or when it could not install it.
  console.error(`guinea-note: the native package ${target.pkg}@${version} is not installed.`);
  console.error(`Reinstall with optional dependencies: npm install guinea-note@${version} --include=optional`);
  console.error(`Or download the ${key} build: https://github.com/cmm-cmm/GuineaNote/releases/tag/v${version}`);
  process.exit(1);
}
if (process.platform !== "win32") {
  try {
    // Tarballs packed on Windows carry no executable bit.
    if ((fs.statSync(binary).mode & 0o111) === 0) fs.chmodSync(binary, 0o755);
  } catch {}
}
const UPDATE_EXIT = 86;
const { kind, prefix } = install();
const args = process.argv.slice(2);
const result = spawnSync(binary, args, {
  stdio: "inherit",
  windowsHide: false,
  env: { ...process.env, GUINEANOTE_NPM: kind },
});
if (result.error) {
  console.error(`guinea-note: cannot start ${binary}: ${result.error.message}`);
  process.exit(1);
}
if (result.signal) process.kill(process.pid, result.signal);
if (result.status === UPDATE_EXIT && kind === "global") process.exit(update());
process.exit(result.status ?? 1);

// Where npm put this package. A global install is <prefix>/lib/node_modules
// (Windows: <prefix>/node_modules beside guinea.cmd); npx uses its cache.
// Any other place (a project, pnpm, Yarn, Bun) is not updated from here.
function install() {
  const modules = path.resolve(__dirname, "..", "..");
  const parts = modules.split(path.sep);
  if (path.basename(modules) !== "node_modules") return { kind: "local" };
  if (parts.includes("_npx")) return { kind: "npx" };
  if (parts.includes(".pnpm")) return { kind: "local" };
  const above = path.dirname(modules);
  if (process.platform === "win32") {
    return fs.existsSync(path.join(above, "guinea.cmd")) ? { kind: "global", prefix: above } : { kind: "local" };
  }
  return path.basename(above) === "lib" ? { kind: "global", prefix: path.dirname(above) } : { kind: "local" };
}

function update() {
  const line = "npm install --global guinea-note@latest --include=optional --no-audit --no-fund";
  // npm.cmd needs a shell; every word is fixed, and the prefix, which may
  // hold spaces, goes through the environment. The folder is node's own, so
  // cmd.exe cannot find another npm in the folder the user is working in.
  // Names are compared without case (npm and Windows do): a NPM_CONFIG_PREFIX
  // set by the user would otherwise win and the new version go elsewhere.
  const others = Object.entries(process.env).filter(([name]) => name.toLowerCase() !== "npm_config_prefix");
  const options = {
    stdio: "inherit",
    cwd: path.dirname(process.execPath),
    env: { ...Object.fromEntries(others), npm_config_prefix: prefix },
  };
  const [npmName, ...npmArgs] = line.split(" ");
  const npm = process.platform === "win32"
    ? spawnSync(line, { ...options, shell: true })
    : spawnSync(npmName, npmArgs, options);
  if (npm.error) console.error(`guinea-note: cannot run npm: ${npm.error.message}`);
  // This file as npm left it, in a new process: the new launcher and binary.
  const again = (more, env = {}) =>
    spawnSync(process.execPath, [__filename, ...more], { stdio: "inherit", env: { ...process.env, ...env } }).status ?? 1;
  const reopens = !args.includes("--update");
  const status = again(["--npm-updated", version, ...(reopens ? ["--reopens"] : [])]);
  return reopens && status === 0 ? again(args, { GUINEANOTE_REOPEN: "1" }) : status;
}
