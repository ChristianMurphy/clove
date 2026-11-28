#!/usr/bin/env node
// Builds the npm packages from a release's CLI tarballs: one package per
// platform holding the binary as released (the macOS ones keep their
// signature), and the launcher that depends on all of them as optional.
//   node scripts/npm/assemble.mjs v0.2.0 <dir with tarballs + checksums.txt> <out dir>
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const [tag, assets, out] = process.argv.slice(2);
if (!tag || !assets || !out) {
  console.error("usage: assemble.mjs <tag> <assets dir> <out dir>");
  process.exit(1);
}
const version = tag.replace(/^v/, "");
if (!/^\d+\.\d+\.\d+(-[0-9A-Za-z.-]+)?$/.test(version)) {
  console.error(`not a version: ${tag}`);
  process.exit(1);
}

const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const scope = "@pierre-borckmans";
const common = {
  version,
  license: "MIT",
  homepage: "https://github.com/pierre-borckmans/clove",
  repository: { type: "git", url: "git+https://github.com/pierre-borckmans/clove.git" },
};
const targets = [
  { target: "aarch64-apple-darwin", os: "darwin", cpu: "arm64" },
  { target: "x86_64-apple-darwin", os: "darwin", cpu: "x64" },
  { target: "aarch64-unknown-linux-gnu", os: "linux", cpu: "arm64" },
  { target: "x86_64-unknown-linux-gnu", os: "linux", cpu: "x64" },
];

const sums = new Map(
  fs
    .readFileSync(path.join(assets, "checksums.txt"), "utf8")
    .trim()
    .split("\n")
    .map((line) => line.split(/\s+/).reverse()),
);
const write = (file, json) => fs.writeFileSync(file, `${JSON.stringify(json, null, 2)}\n`);

fs.rmSync(out, { recursive: true, force: true });
const optional = {};
for (const { target, os, cpu } of targets) {
  const name = `clove-${tag}-${target}`;
  const tarball = path.join(assets, `${name}.tar.gz`);
  const sha = createHash("sha256").update(fs.readFileSync(tarball)).digest("hex");
  if (sha !== sums.get(`${name}.tar.gz`)) {
    console.error(`${name}.tar.gz does not match checksums.txt`);
    process.exit(1);
  }
  const unpacked = path.join(out, ".unpacked");
  fs.mkdirSync(unpacked, { recursive: true });
  execFileSync("tar", ["-xzf", tarball, "-C", unpacked]);

  const pkg = `clove-${os}-${cpu}`;
  const dir = path.join(out, pkg);
  fs.mkdirSync(path.join(dir, "bin"), { recursive: true });
  fs.copyFileSync(path.join(unpacked, name, "clove"), path.join(dir, "bin/clove"));
  fs.chmodSync(path.join(dir, "bin/clove"), 0o755);
  fs.copyFileSync(path.join(root, "LICENSE"), path.join(dir, "LICENSE"));
  write(path.join(dir, "package.json"), {
    name: `${scope}/${pkg}`,
    description: `The clove CLI for ${os} ${cpu}. Install @pierre-borckmans/clove instead.`,
    ...common,
    os: [os],
    cpu: [cpu],
    ...(os === "linux" && { libc: ["glibc"] }),
    files: ["bin"],
    preferUnplugged: true,
  });
  optional[`${scope}/${pkg}`] = version;
}
fs.rmSync(path.join(out, ".unpacked"), { recursive: true });

const launcher = path.join(out, "clove");
fs.mkdirSync(path.join(launcher, "bin"), { recursive: true });
fs.copyFileSync(path.join(root, "packaging/npm/clove.js"), path.join(launcher, "bin/clove.js"));
fs.chmodSync(path.join(launcher, "bin/clove.js"), 0o755);
fs.copyFileSync(path.join(root, "LICENSE"), path.join(launcher, "LICENSE"));
fs.copyFileSync(path.join(root, "README.md"), path.join(launcher, "README.md"));
write(path.join(launcher, "package.json"), {
  name: `${scope}/clove`,
  description: "Copy-on-write git worktrees with dependencies already installed",
  ...common,
  bin: { clove: "bin/clove.js" },
  files: ["bin"],
  engines: { node: ">=18" },
  optionalDependencies: optional,
});

console.log(`assembled ${version} in ${out}`);
