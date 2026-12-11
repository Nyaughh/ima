// Builds a release, signs it, and (with --publish) puts it on GitHub.
//
//   node scripts/release.mjs                  build and sign into dist/release
//   node scripts/release.mjs --publish        ... and publish it as v<version>
//   node scripts/release.mjs --set-version 0.2.0
//
// The version is the one in Cargo.toml; --set-version changes it everywhere
// it is written down. Signing needs the keys from scripts/release-keys.mjs.
//
// What a release is: ima.exe, ima.apk, SHA256SUMS.txt and latest.json. The
// apps read latest.json from the newest release to find out about updates;
// see crates/ima-core/src/update.rs for what it holds and what the signature
// in it covers.
//
// Flags for testing: --no-build (sign what is already in --out),
// --only windows|android, --version X and --base-url URL (to describe a
// release that is not the real one), --out DIR.

import { execFileSync } from "node:child_process";
import { createHash, sign } from "node:crypto";
import { copyFileSync, existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { paths as keys } from "./release-keys.mjs";

const REPO = "Nyaughh/ima";
const root = fileURLToPath(new URL("..", import.meta.url));
const at = (...p) => join(root, ...p);

const args = process.argv.slice(2);
const has = (name) => args.includes(name);
const value = (name) => (args.includes(name) ? args[args.indexOf(name) + 1] : undefined);

const read = (p) => readFileSync(at(p), "utf8");
const cargoVersion = () => /^version = "([^"]+)"/m.exec(read("Cargo.toml"))[1];
/** 1.2.3 -> 10203: what Android compares to decide which build is newer. */
const versionCode = (v) => v.split(".").map(Number).reduce((code, n) => code * 100 + n, 0);

function setVersion(v) {
  if (!/^\d+\.\d+\.\d+$/.test(v)) throw new Error(`"${v}" is not a version like 1.2.3`);
  writeFileSync(at("Cargo.toml"), read("Cargo.toml").replace(/^version = "[^"]+"/m, `version = "${v}"`));
  for (const p of ["package.json", "apps/mobile/package.json", "apps/server/package.json"]) {
    writeFileSync(at(p), read(p).replace(/"version": "[^"]+"/, `"version": "${v}"`));
  }
  const app = JSON.parse(read("apps/mobile/app.json"));
  app.expo.version = v;
  app.expo.android.versionCode = versionCode(v);
  writeFileSync(at("apps/mobile/app.json"), JSON.stringify(app, null, 2) + "\n");
  // Cargo.lock follows on the next build.
  console.log(`version is now ${v} (Android versionCode ${versionCode(v)})`);
}

function run(command, commandArgs, options = {}) {
  console.log(`> ${command} ${commandArgs.join(" ")}`);
  execFileSync(command, commandArgs, { stdio: "inherit", cwd: root, shell: process.platform === "win32", ...options });
}

function build(out, only) {
  if (!only || only === "windows") {
    run("cargo", ["build", "--release", "-p", "ima-desktop"]);
    copyFileSync(at("target/release/ima.exe"), join(out, "ima.exe"));
  }
  if (!only || only === "android") {
    const mobile = at("apps/mobile");
    if (!existsSync(keys.keystore)) throw new Error("no Android keystore: run node scripts/release-keys.mjs first");
    // Where the key is, not the key: see apps/mobile/plugins/release-signing.js.
    const signing = { IMA_KEYSTORE: keys.keystore, IMA_KEYSTORE_PASSWORD_FILE: keys.keystorePassword };
    run("pnpm", ["exec", "expo", "prebuild", "--platform", "android", "--clean", "--no-install"], { cwd: mobile, env: { ...process.env, CI: "1" } });
    const gradlew = process.platform === "win32" ? ".\\gradlew.bat" : "./gradlew";
    // Phones are arm64; x86_64 is the emulator and Chromebooks.
    // Built twice: ima.apk, and ima-basic.apk without music, which Play
    // Protect does not block (see modules/ima-tracker/android/build.gradle).
    for (const [name, basic] of [["ima.apk", false], ["ima-basic.apk", true]]) {
      const args = [":app:assembleRelease", "-PreactNativeArchitectures=arm64-v8a,x86_64", `-PimaBasic=${basic}`, "--console=plain", "-q"];
      run(gradlew, args, { cwd: join(mobile, "android"), env: { ...process.env, ...signing, NODE_ENV: "production" } });
      copyFileSync(join(mobile, "android/app/build/outputs/apk/release/app-release.apk"), join(out, name));
    }
  }
}

const sha256 = (file) => createHash("sha256").update(readFileSync(file)).digest("hex");

function describe(out, version, baseUrl) {
  const manifest = { version };
  const sums = [];
  const entry = (name) => {
    const file = join(out, name);
    if (!existsSync(file)) return null;
    const hash = sha256(file);
    sums.push(`${hash}  ${name}`);
    return { url: `${baseUrl}/${name}`, sha256: hash, size: statSync(file).size };
  };

  const windows = entry("ima.exe");
  if (windows) {
    if (!existsSync(keys.updateKey)) throw new Error("no update key: run node scripts/release-keys.mjs first");
    // Signs "ima windows <version> <sha256>"; the tracker rebuilds the same
    // sentence from what it downloaded and checks it against its public key.
    const statement = Buffer.from(`ima windows ${version} ${windows.sha256}`);
    windows.sig = sign("sha256", statement, { key: readFileSync(keys.updateKey), dsaEncoding: "ieee-p1363" }).toString("hex");
    manifest.windows = windows;
  }
  const android = entry("ima.apk");
  if (android) {
    // No signature here: Android itself refuses an update that is not signed
    // with the key the installed app was signed with.
    manifest.android = { ...android, version_code: versionCode(version) };
  }
  const basic = entry("ima-basic.apk");
  if (basic) manifest.android_basic = { ...basic, version_code: versionCode(version) };

  writeFileSync(join(out, "latest.json"), JSON.stringify(manifest, null, 2) + "\n");
  writeFileSync(join(out, "SHA256SUMS.txt"), sums.join("\n") + "\n");
  return manifest;
}

if (has("--set-version")) {
  setVersion(value("--set-version"));
} else {
  const version = value("--version") ?? cargoVersion();
  const out = value("--out") ?? at("dist/release");
  const baseUrl = value("--base-url") ?? `https://github.com/${REPO}/releases/download/v${version}`;
  mkdirSync(out, { recursive: true });

  if (!value("--version")) {
    const app = JSON.parse(read("apps/mobile/app.json")).expo;
    if (app.version !== version || app.android.versionCode !== versionCode(version)) {
      throw new Error(`apps/mobile/app.json says ${app.version} (${app.android.versionCode}) but Cargo.toml says ${version}: use --set-version`);
    }
  }
  if (!has("--no-build")) build(out, value("--only"));
  const manifest = describe(out, version, baseUrl);
  for (const [platform, file] of Object.entries(manifest)) {
    if (typeof file === "object") console.log(`${platform}: ${(file.size / 1e6).toFixed(1)} MB  ${file.sha256}`);
  }

  if (has("--publish")) {
    const files = ["ima.exe", "ima.apk", "ima-basic.apk", "latest.json", "SHA256SUMS.txt"].map((name) => join(out, name));
    const missing = files.filter((f) => !existsSync(f));
    if (missing.length) throw new Error(`not publishing an incomplete release; missing: ${missing.join(", ")}`);
    // latest.json goes up with everything else, in one step, so the apps
    // never see a release whose files are not there yet.
    // No shell here: it would split the title at its space.
    run("gh", ["release", "create", `v${version}`, ...files, "--repo", REPO, "--title", `ima ${version}`, "--generate-notes"], { shell: false });
  }
}
