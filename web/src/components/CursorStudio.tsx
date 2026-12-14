// SPDX-License-Identifier: GPL-3.0-or-later

import React, { useEffect, useMemo, useRef, useState } from "react";
import {
  Check,
  Copy,
  Crosshair,
  Pause,
  Play,
  SkipBack,
  SkipForward,
} from "lucide-react";
import type { StudioClient } from "../lib/engine";
import { copyToClipboard } from "../lib/session";
import type { DecodedCursorInfo, ProjectSummary } from "../types/studio";

interface CursorStudioProps {
  client: StudioClient;
  summary: ProjectSummary;
  activePath: string;
  onSummaryChange: (summary: ProjectSummary) => void;
  onNotify: (msg: string) => void;
}

export const CursorStudio: React.FC<CursorStudioProps> = ({
  client,
  summary,
  activePath,
  onSummaryChange,
  onNotify,
}) => {
  const [info, setInfo] = useState<DecodedCursorInfo | null>(null);
  const [error, setError] = useState<string | null>(null);
  const [playing, setPlaying] = useState(true);
  const [stepIdx, setStepIdx] = useState(0);
  const [zoom, setZoom] = useState(8);
  const [showHotspot, setShowHotspot] = useState(true);
  const [targetSlot, setTargetSlot] = useState("normal.cur");
  const canvasRef = useRef<HTMLCanvasElement>(null);

  const classicSlots = useMemo(() => client.getDocs().skin.classic_cursors, [client]);

  useEffect(() => {
    try {
      const decoded = client.decodeCursorInfo(activePath);
      setInfo(decoded);
      setError(null);
      setStepIdx(0);
      setPlaying(true);
      if (decoded.classic_slot_file) {
        setTargetSlot(decoded.classic_slot_file);
      }
    } catch (e) {
      setInfo(null);
      setError(String(e));
    }
  }, [client, activePath]);

  // Animation loop for RIFF .ani cursors
  useEffect(() => {
    if (!info || !info.is_animated || !playing || info.steps.length <= 1) return;
    const step = info.steps[stepIdx % info.steps.length];
    const delay = Math.max(16, step?.duration_ms || 100);
    const id = window.setTimeout(() => {
      setStepIdx((s) => (s + 1) % info.steps.length);
    }, delay);
    return () => window.clearTimeout(id);
  }, [info, playing, stepIdx]);

  const currentStep = info?.steps[stepIdx % Math.max(1, info.steps.length)];
  const frameIndex = Math.min(
    currentStep?.frame_index ?? 0,
    Math.max(0, (info?.frames.length ?? 1) - 1)
  );
  const frameMeta = info?.frames[frameIndex];

  // Draw active cursor frame
  useEffect(() => {
    if (!info || !frameMeta || !canvasRef.current) return;
    const rgba = client.decodeCursorFrameRgba(info.path, frameIndex);
    if (!rgba) return;
    const canvas = canvasRef.current;
    canvas.width = frameMeta.width;
    canvas.height = frameMeta.height;
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    ctx.putImageData(new ImageData(new Uint8ClampedArray(rgba), frameMeta.width, frameMeta.height), 0, 0);
  }, [client, info, frameIndex, frameMeta]);

  if (error || !info || !frameMeta) {
    return (
      <div className="h-full flex items-center justify-center bg-[#0b0e14] p-6">
        <div className="bg-[#141923] border border-rose-500/35 rounded-xl p-5 max-w-md text-center space-y-2">
          <div className="text-[13.5px] font-semibold text-rose-300">Cursor Decode Error</div>
          <p className="text-[12px] text-slate-400">{error || "No cursor selected."}</p>
        </div>
      </div>
    );
  }

  const modernSnippet = `<cursor id="cursor.${info.path.replace(/[^a-z0-9]/gi, "_")}" bitmap="${info.path}" />`;

  return (
    <div className="h-full flex flex-col bg-[#0b0e14] overflow-hidden select-none">
      {/* Header Toolbar */}
      <div className="min-h-10 px-3 py-1.5 bg-[#11151d] border-b border-[#222938] flex flex-wrap items-center gap-3 shrink-0">
        <span className="font-mono-code text-[12.5px] font-semibold text-[#5ce0b8]">
          {info.path}
        </span>
        <span className="text-[11px] px-2 py-0.5 rounded bg-violet-500/15 text-violet-300 border border-violet-500/30">
          {info.is_animated
            ? `Animated (${info.frames.length} frames, ${info.steps.length} steps)`
            : "Static Cursor"}
        </span>

        <div className="flex items-center gap-1 ml-auto">
          {[2, 4, 8, 12, 16].map((z) => (
            <button
              key={z}
              type="button"
              onClick={() => setZoom(z)}
              className={`px-1.5 py-0.5 rounded text-[11px] font-mono-code ${
                zoom === z
                  ? "bg-[#1a3a35] text-[#5ce0b8]"
                  : "text-slate-400 hover:text-slate-200 hover:bg-[#1a2232]"
              }`}
            >
              {z}×
            </button>
          ))}
          <button
            type="button"
            onClick={() => setShowHotspot((v) => !v)}
            className={`ml-1 flex items-center gap-1 px-2 py-0.5 rounded text-[11px] border ${
              showHotspot
                ? "bg-amber-500/20 text-amber-200 border-amber-400/50"
                : "bg-[#151a24] text-slate-400 border-[#263044]"
            }`}
          >
            <Crosshair className="w-3 h-3" />
            <span>Hotspot</span>
          </button>
        </div>
      </div>

      {/* Main Content */}
      <div className="flex-1 overflow-y-auto p-6 flex flex-col items-center gap-6 canvas-backdrop-dots">
        {/* Preview Stage */}
        <div className="bg-[#121721] border border-[#283246] rounded-2xl p-6 shadow-2xl flex flex-col items-center gap-4">
          <div
            style={{
              width: frameMeta.width * zoom,
              height: frameMeta.height * zoom,
            }}
            className="relative canvas-backdrop-checker ring-1 ring-white/15"
          >
            <canvas
              ref={canvasRef}
              style={{
                width: frameMeta.width * zoom,
                height: frameMeta.height * zoom,
              }}
              className="block pixelated"
            />
            {showHotspot && (
              <div
                style={{
                  left: (frameMeta.hot_x + 0.5) * zoom,
                  top: (frameMeta.hot_y + 0.5) * zoom,
                }}
                className="pointer-events-none absolute -translate-x-1/2 -translate-y-1/2"
              >
                <div className="w-5 h-5 rounded-full border-2 border-amber-400 flex items-center justify-center">
                  <div className="w-1.5 h-1.5 rounded-full bg-amber-400" />
                </div>
              </div>
            )}
          </div>

          <div className="flex items-center gap-4 text-[11.5px] font-mono-code text-slate-400">
            <span>
              Size: {frameMeta.width}×{frameMeta.height}px
            </span>
            <span>
              Hotspot: ({frameMeta.hot_x}, {frameMeta.hot_y})
            </span>
            <span>{info.byte_len} bytes</span>
          </div>

          {/* Animation Controls */}
          {info.is_animated && (
            <div className="w-full flex items-center gap-2 pt-2 border-t border-[#222a3a]">
              <button
                type="button"
                onClick={() => setPlaying((p) => !p)}
                className="p-1.5 rounded-md bg-[#1a3c36] text-[#5ce0b8] hover:bg-[#214b44]"
              >
                {playing ? <Pause className="w-3.5 h-3.5" /> : <Play className="w-3.5 h-3.5" />}
              </button>
              <button
                type="button"
                onClick={() => {
                  setPlaying(false);
                  setStepIdx((s) => (s - 1 + info.steps.length) % info.steps.length);
                }}
                className="p-1.5 rounded-md bg-[#171d29] text-slate-300 hover:bg-[#222b3d]"
              >
                <SkipBack className="w-3.5 h-3.5" />
              </button>
              <button
                type="button"
                onClick={() => {
                  setPlaying(false);
                  setStepIdx((s) => (s + 1) % info.steps.length);
                }}
                className="p-1.5 rounded-md bg-[#171d29] text-slate-300 hover:bg-[#222b3d]"
              >
                <SkipForward className="w-3.5 h-3.5" />
              </button>
              <input
                type="range"
                min={0}
                max={Math.max(0, info.steps.length - 1)}
                value={stepIdx}
                onChange={(e) => {
                  setPlaying(false);
                  setStepIdx(Number(e.target.value));
                }}
                className="flex-1 accent-[#4ae3b5]"
              />
              <span className="text-[11px] font-mono-code text-slate-400">
                #{frameIndex} · {currentStep?.duration_ms ?? 0}ms
              </span>
            </div>
          )}
        </div>

        {/* Classic Slot Assignment or Modern XML Card */}
        <div className="w-full max-w-lg bg-[#121721] border border-[#242d3e] rounded-xl p-4 space-y-3">
          {info.classic_slot_desc && (
            <div className="p-2.5 rounded-lg bg-teal-500/10 border border-teal-500/25 text-[12px] text-teal-200">
              <strong className="font-mono-code">{info.classic_slot_file}</strong> ({info.classic_slot_window}):{" "}
              {info.classic_slot_desc}
            </div>
          )}

          {summary.is_classic ? (
            <div className="space-y-2">
              <div className="text-[12px] font-semibold text-slate-200">
                Assign to Winamp Classic Cursor Slot
              </div>
              <div className="flex items-center gap-2">
                <select
                  value={targetSlot}
                  onChange={(e) => setTargetSlot(e.target.value)}
                  className="flex-1 bg-[#0b0e14] border border-[#283246] rounded-md px-2.5 py-1.5 text-[12px] font-mono-code text-slate-200 outline-none"
                >
                  {classicSlots.map((sl) => (
                    <option key={sl.file} value={sl.file}>
                      {sl.file} ({sl.window})
                    </option>
                  ))}
                </select>
                <button
                  type="button"
                  onClick={() => {
                    const next = client.assignCursorSlot(info.path, targetSlot);
                    onSummaryChange(next);
                    onNotify(`Assigned ${info.path} -> ${targetSlot}`);
                  }}
                  className="flex items-center gap-1.5 px-3 py-1.5 rounded-md bg-[#1a433b] hover:bg-[#22584d] border border-[#368875] text-[#e6fff7] text-[12px] font-medium"
                >
                  <Check className="w-3.5 h-3.5" />
                  <span>Assign</span>
                </button>
              </div>
            </div>
          ) : (
            <div className="space-y-2">
              <div className="text-[12px] font-semibold text-slate-200">
                Modern XML Reference
              </div>
              <div className="flex items-center gap-2">
                <code className="flex-1 bg-[#0b0e14] border border-[#242c3c] rounded px-2.5 py-1.5 text-[11.5px] font-mono-code text-amber-200 overflow-x-auto">
                  {modernSnippet}
                </code>
                <button
                  type="button"
                  onClick={async () => {
                    await copyToClipboard(modernSnippet);
                    onNotify("Copied <cursor> XML snippet");
                  }}
                  className="p-2 rounded-md bg-[#1a2232] hover:bg-[#222d42] text-slate-200"
                  title="Copy XML snippet"
                >
                  <Copy className="w-3.5 h-3.5" />
                </button>
              </div>
            </div>
          )}
        </div>
      </div>
    </div>
  );
};
