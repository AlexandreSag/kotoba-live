// Run from the repository root with one or more live.jsonl paths.
import { build } from "esbuild";
import { createReadStream } from "node:fs";
import { createInterface } from "node:readline";

const { outputFiles } = await build({
  entryPoints: ["src/lib/subtitle.ts"], platform: "node", format: "esm", bundle: true, write: false,
});
const { advanceOverlay, resolveOverlayCue } = await import(
  "data:text/javascript;base64," + Buffer.from(outputFiles[0].contents).toString("base64")
);

function count() {
  let last = "";
  const stats = { changes: 0, shorterPrefixOrSuffix: 0 };
  return {
    stats,
    add(cue) {
      const current = cue.original.normalize("NFKC").replace(/[^\p{L}\p{N}]/gu, "");
      if (current && current !== last) {
        stats.changes++;
        if (last.startsWith(current) || last.endsWith(current)) stats.shorterPrefixOrSuffix++;
      }
      last = current;
    },
  };
}

for (const path of process.argv.slice(2)) {
  const raw = count(), stable = count();
  let start, frame = null;
  for await (const line of createInterface({ input: createReadStream(path) })) {
    const event = JSON.parse(line);
    if (event.type === "live_start") start = event;
    if (event.type !== "snapshot") continue;
    const snapshot = { ...event, sessionId: start.sessionId, translated: !!start.target,
      targetLanguage: start.target, bilingual: start.bilingual };
    raw.add(resolveOverlayCue(snapshot));
    frame = advanceOverlay(frame, snapshot);
    stable.add(frame.cue);
  }
  console.log(JSON.stringify({ path, raw: raw.stats, stable: stable.stats }));
}
