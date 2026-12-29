// Puts eSpeak NG's program into src-tauri/resources/espeak-ng, so the Windows
// installer includes it. Kokoro can't read without it, and this repo only has
// its language data. Runs before every Windows build (see
// tauri.windows.conf.json) and in .github/workflows/build.yml.
//
// The files come from eSpeak NG's official release, which is unpacked and not
// installed. Once they are in place, nothing is downloaded again.
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  copyFileSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  rmSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

const MSI_URL =
  "https://github.com/espeak-ng/espeak-ng/releases/download/1.52.0/espeak-ng.msi";
// The release publishes no checksums. These are the ones of the files as first
// downloaded; to update eSpeak NG, change the URL and all three.
const MSI_SHA256 =
  "7f673c709ea5dd579d3b5ebb98688cc575328a6ab7438d2bc405b88cedaeafb9";
const FILES = {
  "espeak-ng.exe":
    "3080ec3822c1b266ef557c710bc79a97d20a7ab133a34bac308b81ab0afc733e",
  "libespeak-ng.dll":
    "e737572df0a35a32b7bd444537c661c1c916b13b0b91351030c7f1d531307beb",
};
const DESTINATION = join(
  import.meta.dirname,
  "../src-tauri/resources/espeak-ng",
);

const sha256 = (data: Uint8Array) =>
  createHash("sha256").update(data).digest("hex");

const hasAllFiles = (dir: string) =>
  Object.entries(FILES).every(([name, hash]) => {
    const path = join(dir, name);
    return existsSync(path) && sha256(readFileSync(path)) === hash;
  });

async function fetchFiles(workDir: string) {
  console.log(`Downloading ${MSI_URL}`);
  const response = await fetch(MSI_URL);
  if (!response.ok) throw new Error(`the download failed: ${response.status}`);
  const msi = new Uint8Array(await response.arrayBuffer());
  const actual = sha256(msi);
  if (actual !== MSI_SHA256) {
    throw new Error(`the download's SHA-256 is ${actual}, not ${MSI_SHA256}`);
  }

  const msiPath = join(workDir, "espeak-ng.msi");
  const unpacked = join(workDir, "unpacked");
  writeFileSync(msiPath, msi);
  // /a unpacks without installing. msiexec wants the quotes around the paths
  // only, not around the whole argument, so they are written by hand.
  const { status, error } = spawnSync(
    "msiexec",
    ["/a", `"${msiPath}"`, "/qn", `TARGETDIR="${unpacked}"`],
    { windowsVerbatimArguments: true },
  );
  if (error) throw error;
  if (status !== 0) throw new Error(`msiexec failed with exit code ${status}`);

  const source = join(unpacked, "eSpeak NG");
  if (!hasAllFiles(source)) {
    throw new Error("the unpacked files aren't the expected ones");
  }
  mkdirSync(DESTINATION, { recursive: true });
  for (const name of Object.keys(FILES)) {
    copyFileSync(join(source, name), join(DESTINATION, name));
  }
}

if (hasAllFiles(DESTINATION)) {
  console.log("eSpeak NG is already in place");
} else {
  const workDir = mkdtempSync(join(tmpdir(), "parrot-espeak-ng-"));
  try {
    await fetchFiles(workDir);
    console.log(`Put eSpeak NG into ${DESTINATION}`);
  } catch (error) {
    console.error(
      `Couldn't get eSpeak NG, which the installer needs: ${error instanceof Error ? error.message : error}`,
    );
    process.exitCode = 1;
  } finally {
    rmSync(workDir, { recursive: true, force: true });
  }
}
