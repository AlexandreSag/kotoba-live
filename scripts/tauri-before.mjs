#!/usr/bin/env node
// Tauri before-dev / before-build hook (configured in src-tauri/tauri.conf.json).
//
// Usage: node scripts/tauri-before.mjs <dev|build>
//
// On Windows the ONNX Runtime prebuilt linked by `ort-sys` needs `DirectML.dll`
// next to the executable. `ort-sys` copies that DLL into the cargo target directory
// from its own build script, but `tauri-build` validates and copies bundle resources
// while compiling the app crate — before normal dependencies such as `ort-sys` run.
// This hook therefore compiles `kotoba-core` (and with it `ort-sys`) first on
// Windows and stages `DirectML.dll` in `src-tauri/resources/`, where
// `src-tauri/tauri.windows.conf.json` picks it up for `tauri-build` and NSIS.
//
// On other platforms the hook only runs the frontend build or the Vite dev server.
import { spawn, spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, statSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const mode = process.argv[2] === "dev" ? "dev" : "build";
const isWindows = process.platform === "win32";

function runSync(commandLine, extra = {}) {
  const result = spawnSync(commandLine, {
    cwd: root,
    stdio: "inherit",
    shell: true,
    ...extra,
  });
  if (result.error) {
    console.error(`[kotoba] ${result.error.message}`);
    process.exit(1);
  }
  if (result.status !== 0) {
    process.exit(result.status ?? 1);
  }
}

function cargoTargetDirectory() {
  const envTarget = process.env.CARGO_TARGET_DIR?.trim();
  if (envTarget) return resolve(root, envTarget);
  const result = spawnSync("cargo metadata --format-version 1 --no-deps", {
    cwd: root,
    encoding: "utf8",
    shell: true,
  });
  if (result.status !== 0) {
    console.error(result.stderr || "[kotoba] cargo metadata failed");
    process.exit(1);
  }
  const metadata = JSON.parse(result.stdout);
  if (typeof metadata.target_directory !== "string") {
    console.error("[kotoba] cargo metadata did not report a target_directory");
    process.exit(1);
  }
  return metadata.target_directory;
}

function stageOrtRuntimeForWindows() {
  const profile = mode === "dev" ? "debug" : "release";
  console.log(`[kotoba] Preparing ONNX Runtime runtime (DirectML.dll, ${profile}) for Windows…`);

  const cargoArgs = ["cargo", "build", "-p", "kotoba-core", "--lib"];
  if (profile === "release") cargoArgs.push("--release");
  runSync(cargoArgs.join(" "));

  const source = join(cargoTargetDirectory(), profile, "DirectML.dll");
  if (!existsSync(source)) {
    console.error(
      `[kotoba] expected ONNX Runtime to provide ${source}, but the file was not found after building kotoba-core`,
    );
    process.exit(1);
  }

  const outDir = join(root, "src-tauri", "resources");
  mkdirSync(outDir, { recursive: true });
  const dest = join(outDir, "DirectML.dll");
  const srcStat = statSync(source);
  const dstStat = existsSync(dest) ? statSync(dest) : null;
  const upToDate = dstStat !== null && dstStat.size === srcStat.size && dstStat.mtimeMs >= srcStat.mtimeMs;
  if (!upToDate) {
    copyFileSync(source, dest);
  }
  console.log(`[kotoba] staged ${dest} (${(srcStat.size / 1_048_576).toFixed(1)} MB)`);
}

if (isWindows) {
  stageOrtRuntimeForWindows();
}

if (mode === "dev") {
  // Run Vite directly so the process tree stays short and terminates cleanly.
  const viteBin = join(root, "node_modules", "vite", "bin", "vite.js");
  if (!existsSync(viteBin)) {
    console.error("[kotoba] Vite is not installed. Run `npm ci` first.");
    process.exit(1);
  }
  const child = spawn(process.execPath, [viteBin], { cwd: root, stdio: "inherit" });
  const forward = (signal) => {
    if (!child.killed) child.kill(signal);
  };
  process.on("SIGINT", () => forward("SIGINT"));
  process.on("SIGTERM", () => forward("SIGTERM"));
  child.on("exit", (code, signal) => {
    if (signal) {
      process.kill(process.pid, signal);
    } else {
      process.exit(code ?? 0);
    }
  });
} else {
  runSync("npm run build");
}
