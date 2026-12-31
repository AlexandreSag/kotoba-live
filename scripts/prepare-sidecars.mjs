#!/usr/bin/env node
// Copies static FFmpeg / FFprobe binaries into src-tauri/binaries with Tauri's
// target-triple suffix (`ffmpeg-<triple>[.exe]`). Used by CI and release builds.
//
// Requires `ffmpeg-static` and `ffprobe-static` to be installed (they are fetched by
// `npm install --no-save ffmpeg-static ffprobe-static` and contain per-platform binaries).
import { execFileSync } from "node:child_process";
import { chmodSync, copyFileSync, mkdirSync, existsSync } from "node:fs";
import { createRequire } from "node:module";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const require = createRequire(import.meta.url);
const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const outDir = join(root, "src-tauri", "binaries");
mkdirSync(outDir, { recursive: true });

function hostTriple() {
  const out = execFileSync("rustc", ["-vV"], { encoding: "utf8" });
  const match = out.match(/^host:\s*(\S+)/m);
  if (!match) throw new Error("cannot determine Rust host triple from rustc -vV");
  return match[1];
}

const triple = process.env.TAURI_TARGET_TRIPLE || hostTriple();
const ext = triple.includes("windows") ? ".exe" : "";

let ffmpegPath;
try {
  ffmpegPath = require("ffmpeg-static");
} catch {
  ffmpegPath = process.env.FFMPEG_BIN || "";
}
if (!ffmpegPath || !existsSync(ffmpegPath)) {
  console.error("ffmpeg binary not found. Install ffmpeg-static or set FFMPEG_BIN.");
  process.exit(1);
}

let ffprobePath = process.env.FFPROBE_BIN || "";
if (!ffprobePath) {
  try {
    ffprobePath = require("ffprobe-static").path;
  } catch {
    ffprobePath = "";
  }
}
if (!ffprobePath || !existsSync(ffprobePath)) {
  console.error("ffprobe binary not found. Install ffprobe-static or set FFPROBE_BIN.");
  process.exit(1);
}

for (const [name, src] of [
  ["ffmpeg", ffmpegPath],
  ["ffprobe", ffprobePath],
]) {
  const dest = join(outDir, `${name}-${triple}${ext}`);
  copyFileSync(src, dest);
  if (!ext) chmodSync(dest, 0o755);
  console.log(`${name}: ${src} -> ${dest}`);
}
