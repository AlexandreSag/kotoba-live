import { useEffect, useMemo, useRef } from "react";
import { listen } from "@tauri-apps/api/event";
import type { LiveLevel } from "../lib/types";

const BAR_COUNT = 38;

/**
 * Organic audio-level visualiser fed by the `live://level` events of the capture worker.
 * Uses requestAnimationFrame only while a session is active.
 */
export function LevelMeter({ active, bars = BAR_COUNT }: { active: boolean; bars?: number }) {
  const containerRef = useRef<HTMLDivElement>(null);
  const barRefs = useRef<(HTMLSpanElement | null)[]>([]);
  const levelRef = useRef(0);
  const phases = useMemo(
    () => Array.from({ length: bars }, (_, i) => i * 0.73 + Math.sin(i * 1.37) * 1.8),
    [bars],
  );

  useEffect(() => {
    if (!active) {
      levelRef.current = 0;
      barRefs.current.forEach((el) => {
        if (el) {
          el.style.transform = "scaleY(0.12)";
          el.style.opacity = "0.28";
        }
      });
      return;
    }
    let cancelled = false;
    let unlisten: (() => void) | null = null;
    let smooth = 0;
    let raf = 0;
    let last = performance.now();
    const heights = new Float32Array(bars).fill(0.12);

    listen<LiveLevel>("live://level", (event) => {
      const lvl = Math.max(0, Math.min(1, event.payload.level));
      levelRef.current = lvl;
    })
      .then((un) => {
        if (cancelled) un();
        else unlisten = un;
      })
      .catch(() => {});

    const tick = (now: number) => {
      const dt = Math.min(0.05, (now - last) / 1000);
      last = now;
      const t = now / 1000;
      // Slight compression so quiet speech still moves the meter visibly.
      const target = Math.pow(levelRef.current, 0.6);
      smooth += (target - smooth) * Math.min(1, dt * 14);

      const els = barRefs.current;
      for (let i = 0; i < bars; i++) {
        const center = 1 - Math.abs((i / (bars - 1)) * 2 - 1);
        const wobble = 0.5 + 0.5 * Math.sin(t * (2.1 + (i % 5) * 0.42) + phases[i]);
        const targetH = 0.12 + smooth * (0.22 + 0.68 * (0.45 * center + 0.55 * wobble));
        heights[i] += (targetH - heights[i]) * Math.min(1, dt * (10 + (i % 3) * 3));
        const el = els[i];
        if (el) {
          el.style.transform = `scaleY(${heights[i].toFixed(3)})`;
          el.style.opacity = String(0.45 + Math.min(0.55, heights[i] * 0.8));
        }
      }
      raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => {
      cancelled = true;
      cancelAnimationFrame(raf);
      if (unlisten) unlisten();
    };
  }, [active, bars, phases]);

  return (
    <div ref={containerRef} className={`level-meter${active ? " is-live" : ""}`} aria-hidden="true">
      {Array.from({ length: bars }, (_, i) => (
        <span
          key={i}
          ref={(el) => {
            barRefs.current[i] = el;
          }}
          className="level-bar"
        />
      ))}
    </div>
  );
}
