// Makes the two keys releases are signed with, once, and keeps them out of
// the repo. Run with: node scripts/release-keys.mjs
//
//   update-key.pem          signs the Windows release (ECDSA P-256)
//   android.keystore        signs the Android app
//   android-password.txt    the keystore's password
//
// They go in ~/.ima-release (or IMA_RELEASE_KEYS). Nothing here prints a key
// or a password, and an existing key is never replaced: every installed copy
// only accepts updates signed with the keys it was built against, so losing
// them means everyone has to install by hand again. Back the folder up.
//
// The public half of the Windows key is written into the tracker's source.

import { execFileSync } from "node:child_process";
import { createPrivateKey, createPublicKey, generateKeyPairSync, randomBytes } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

export const keysDir = process.env.IMA_RELEASE_KEYS || join(homedir(), ".ima-release");
const root = fileURLToPath(new URL("..", import.meta.url));
const publicKeyFile = join(root, "apps/desktop/src/win/update_key.rs");

export const paths = {
  updateKey: join(keysDir, "update-key.pem"),
  keystore: join(keysDir, "android.keystore"),
  keystorePassword: join(keysDir, "android-password.txt"),
};

function ownerOnly(path) {
  if (process.platform === "win32") {
    // Drop inherited access, leave the current user.
    execFileSync("icacls", [path, "/inheritance:r", "/grant:r", `${process.env.USERNAME}:F`], { stdio: "ignore" });
  }
}

function writePublicKey() {
  const jwk = createPublicKey(createPrivateKey(readFileSync(paths.updateKey))).export({ format: "jwk" });
  const bytes = Buffer.concat([Buffer.from(jwk.x, "base64url"), Buffer.from(jwk.y, "base64url")]);
  const rows = [];
  for (let i = 0; i < bytes.length; i += 16) rows.push("    " + [...bytes.subarray(i, i + 16)].map((b) => `0x${b.toString(16).padStart(2, "0")}`).join(", ") + ",");
  writeFileSync(
    publicKeyFile,
    `//! The public half of the key releases are signed with (ECDSA P-256, X then\n//! Y). Written by scripts/release-keys.mjs; the private half is not in the\n//! repo.\n\npub const PUBLIC_KEY: [u8; 64] = [\n${rows.join("\n")}\n];\n`,
  );
}

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  mkdirSync(keysDir, { recursive: true });

  if (existsSync(paths.updateKey)) {
    console.log("update key: already there, kept");
  } else {
    const { privateKey } = generateKeyPairSync("ec", { namedCurve: "P-256" });
    writeFileSync(paths.updateKey, privateKey.export({ type: "pkcs8", format: "pem" }), { mode: 0o600 });
    ownerOnly(paths.updateKey);
    console.log("update key: made");
  }
  writePublicKey();
  console.log(`public key: written to ${publicKeyFile}`);

  if (existsSync(paths.keystore)) {
    console.log("android keystore: already there, kept");
  } else {
    writeFileSync(paths.keystorePassword, randomBytes(24).toString("base64url"), { mode: 0o600 });
    ownerOnly(paths.keystorePassword);
    const keytool = process.env.JAVA_HOME ? join(process.env.JAVA_HOME, "bin", "keytool") : "keytool";
    execFileSync(
      keytool,
      ["-genkeypair", "-keystore", paths.keystore, "-storetype", "PKCS12", "-alias", "ima", "-keyalg", "RSA", "-keysize", "3072", "-validity", "10950", "-dname", "CN=ima", "-storepass:file", paths.keystorePassword],
      { stdio: "ignore" },
    );
    ownerOnly(paths.keystore);
    console.log("android keystore: made");
  }
  console.log(`keys are in ${keysDir}`);
}
