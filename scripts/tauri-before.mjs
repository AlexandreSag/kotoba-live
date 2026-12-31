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
// On Windows it also stages the Microsoft Visual C++ runtime DLLs (MSVCP140.dll,
// MSVCP140_1.dll, VCRUNTIME140.dll, VCRUNTIME140_1.dll) from the Visual Studio
// installation into the same folder, so the installer deploys them app-local next
// to kotoba-live.exe: clean Windows machines have no VC++ Redistributable installed
// and otherwise refuse to start the executable at all.
//
// On other platforms the hook only runs the frontend build or the Vite dev server.
import { spawn, spawnSync } from "node:child_process";
import { copyFileSync, existsSync, mkdirSync, readdirSync, statSync } from "node:fs";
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

// kotoba-live.exe links the C/C++ runtime dynamically (MSVCP140.dll, MSVCP140_1.dll,
// VCRUNTIME140.dll, VCRUNTIME140_1.dll) through its C++ dependencies, and clean Windows
// installations do not ship them. They are staged app-local next to the executable
// (Microsoft's supported "local deployment") so the installer never depends on a
// pre-installed Visual C++ Redistributable.
const VC_RUNTIME_DLLS = ["msvcp140.dll", "msvcp140_1.dll", "vcruntime140.dll", "vcruntime140_1.dll"];

function vcRuntimeCandidates() {
  const dirs = [];
  const envRedist = process.env.VCToolsRedistDir?.trim();
  if (envRedist) dirs.push(join(envRedist, "x64", "Microsoft.VC143.CRT"));
  const roots = [];
  try {
    const programFilesX86 = process.env["ProgramFiles(x86)"] || "C:\\Program Files (x86)";
    const vswhere = join(programFilesX86, "Microsoft Visual Studio", "Installer", "vswhere.exe");
    if (existsSync(vswhere)) {
      const result = spawnSync(vswhere, ["-latest", "-products", "*", "-property", "installationPath"], {
        encoding: "utf8",
      });
      const installPath = (result.stdout || "").trim();
      if (result.status === 0 && installPath) roots.push(join(installPath, "VC", "Redist", "MSVC"));
    }
  } catch {
    /* fall through to the default install roots */
  }
  for (const edition of ["Enterprise", "Professional", "Community", "BuildTools"]) {
    roots.push(join("C:\\Program Files\\Microsoft Visual Studio", "2022", edition, "VC", "Redist", "MSVC"));
  }
  for (const root of roots) {
    if (!existsSync(root)) continue;
    const versions = readdirSync(root, { withFileTypes: true })
      .filter((entry) => entry.isDirectory())
      .map((entry) => entry.name)
      .sort()
      .reverse();
    for (const version of versions) {
      dirs.push(join(root, version, "x64", "Microsoft.VC143.CRT"));
    }
  }
  return dirs;
}

function stageVcRuntimeForWindows() {
  const sourceDir = vcRuntimeCandidates().find((dir) => VC_RUNTIME_DLLS.every((file) => existsSync(join(dir, file))));
  if (!sourceDir) {
    console.error(
      `[kotoba] could not locate the Microsoft Visual C++ runtime DLLs (${VC_RUNTIME_DLLS.join(", ")}).\n` +
        "         Install the Visual Studio \"Desktop development with C++\" workload (or run from a Developer PowerShell) and retry.",
    );
    process.exit(1);
  }
  const outDir = join(root, "src-tauri", "resources");
  mkdirSync(outDir, { recursive: true });
  for (const file of VC_RUNTIME_DLLS) {
    const source = join(sourceDir, file);
    const dest = join(outDir, file);
    const srcStat = statSync(source);
    const dstStat = existsSync(dest) ? statSync(dest) : null;
    if (dstStat === null || dstStat.size !== srcStat.size) {
      copyFileSync(source, dest);
    }
  }
  console.log(`[kotoba] staged the VC++ runtime DLLs from ${sourceDir}`);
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
  stageVcRuntimeForWindows();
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
