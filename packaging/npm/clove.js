#!/usr/bin/env node
"use strict";
const { spawn } = require("node:child_process");

const scope = "@pierre-borckmans";
const supported = ["darwin-arm64", "darwin-x64", "linux-arm64", "linux-x64"];
const platform = `${process.platform}-${process.arch}`;

if (!supported.includes(platform)) {
  console.error(`clove has no build for ${platform}. It runs on macOS and Linux, arm64 and x64.`);
  process.exit(1);
}

const pkg = `${scope}/clove-${platform}`;
let bin;
try {
  bin = require.resolve(`${pkg}/bin/clove`);
} catch {
  console.error(
    `clove: ${pkg} is not installed. npm skips it when optional dependencies are\n` +
      `omitted (--omit=optional), or on Linux without glibc. Reinstall @pierre-borckmans/clove.`,
  );
  process.exit(1);
}

const child = spawn(bin, process.argv.slice(2), { stdio: "inherit" });

// Ctrl-C reaches clove from the terminal already; don't die before it does.
process.on("SIGINT", () => {});
for (const sig of ["SIGTERM", "SIGHUP"]) process.on(sig, () => child.kill(sig));

child.on("error", (err) => {
  console.error(`clove: ${err.message}`);
  process.exit(1);
});
child.on("exit", (code, signal) => {
  if (signal) {
    process.removeAllListeners(signal);
    process.kill(process.pid, signal);
  } else {
    process.exit(code ?? 1);
  }
});
