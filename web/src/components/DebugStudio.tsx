// SPDX-License-Identifier: GPL-3.0-or-later

import React, { useEffect, useMemo, useRef, useState } from "react";
import {
  Activity,
  AlertTriangle,
  CheckCircle2,
  ChevronLeft,
  ChevronRight,
  Copy,
  Cpu,
  Crosshair,
  Layers,
  Paintbrush,
  Pause,
  Play,
  Search,
  StepForward,
  Terminal,
  Trash2,
  XCircle,
} from "lucide-react";
import type { StudioClient } from "../lib/engine";
import { copyToClipboard, loadUiPrefs, patchUiPrefs } from "../lib/session";
import type { DrawCmdInfo, ProjectSummary, Rect, WindowInfo } from "../types/studio";

interface DebugStudioProps {
  client: StudioClient;
  summary: ProjectSummary;
  windows: WindowInfo[];
  onHoverDrawRect: (hit: { windowId: number; rect: Rect } | null) => void;
  onReplayLimitChange: (limit: { windowId: number; maxCmds: number } | null) => void;
  onOpenFile: (path: string, line?: number) => void;
  onPaintAsset: (file: string, zoneId?: string) => void;
  onInspectObject: (windowId: number, objId: number) => void;
  onNotify: (msg: string) => void;
  frameVersion: number;
}

type KindFilter = "all" | "Image" | "Fill" | "Text" | "Pixels" | "Clip" | "changed";

function cmdFingerprint(c: DrawCmdInfo): string {
  const r = c.rect ? `${c.rect.left},${c.rect.top},${c.rect.width},${c.rect.height}` : "";
  return `${c.kind}|${r}|${c.bitmap_id ?? ""}|${c.text ?? ""}|${c.scroll ?? ""}|${c.color_hex ?? ""}|${c.alpha ?? ""}|${c.pixel_hash ?? ""}`;
}

export const DebugStudio: React.FC<DebugStudioProps> = ({
  client,
  summary,
  windows,
  onHoverDrawRect,
  onReplayLimitChange,
  onOpenFile,
  onPaintAsset,
  onInspectObject,
  onNotify,
  frameVersion,
}) => {
  const [tab, setTab] = useState<"draw" | "validate" | "maki" | "console">(
    () => loadUiPrefs().debugTab || "draw"
  );
  const [selectedWinId, setSelectedWinId] = useState<number>(windows[0]?.id ?? 1);
  const [selectedScript, setSelectedScript] = useState<string>("");
  const [makiCodeView, setMakiCodeView] = useState<"decompiled" | "bytecode">(
    () => loadUiPrefs().debugMakiView || "decompiled"
  );

  useEffect(() => {
    patchUiPrefs({ debugTab: tab, debugMakiView: makiCodeView });
  }, [tab, makiCodeView]);
  const [consoleTick, setConsoleTick] = useState(0);

  // Draw List Inspector state
  const [frozen, setFrozen] = useState(false);
  const [frozenCmds, setFrozenCmds] = useState<DrawCmdInfo[]>([]);
  const [kindFilter, setKindFilter] = useState<KindFilter>("all");
  const [drawSearch, setDrawSearch] = useState("");
  const [rawView, setRawView] = useState(false);
  const [selectedCmdIdx, setSelectedCmdIdx] = useState<number | null>(null);
  const [replayActive, setReplayActive] = useState(false);
  const [replayCount, setReplayCount] = useState<number>(0);

  // Live change tracking across frames
  const prevFingerprintsRef = useRef<string[]>([]);
  const changedSincePrevRef = useRef<Set<number>>(new Set());
  const recentChangedFramesRef = useRef<Map<number, number>>(new Map());
  const sampleCounterRef = useRef(0);

  const activeWinId = windows.some((w) => w.id === selectedWinId)
    ? selectedWinId
    : windows[0]?.id ?? 0;

  // Live draw commands (updates smoothly on frameVersion unless frozen)
  const liveCmds = useMemo(() => {
    if (tab !== "draw" || !activeWinId || frozen) return frozenCmds;
    void frameVersion;
    const cmds = client.drawList(activeWinId);
    sampleCounterRef.current += 1;
    const tick = sampleCounterRef.current;
    const nextFps = cmds.map(cmdFingerprint);
    const prevFps = prevFingerprintsRef.current;
    const changed = new Set<number>();

    if (prevFps.length > 0) {
      for (let i = 0; i < nextFps.length; i++) {
        if (i >= prevFps.length || prevFps[i] !== nextFps[i]) {
          changed.add(i);
          recentChangedFramesRef.current.set(i, tick);
        }
      }
    }
    prevFingerprintsRef.current = nextFps;
    changedSincePrevRef.current = changed;
    return cmds;
  }, [client, tab, activeWinId, frameVersion, frozen, frozenCmds]);

  const drawCmds = frozen ? frozenCmds : liveCmds;

  // Reset per-window change tracking when switching windows
  useEffect(() => {
    prevFingerprintsRef.current = [];
    recentChangedFramesRef.current.clear();
    setSelectedCmdIdx(null);
    setReplayActive(false);
    onReplayLimitChange(null);
  }, [activeWinId, onReplayLimitChange]);

  // Clear replay limit when leaving Draw tab or unmounting
  useEffect(() => {
    if (tab !== "draw" || !replayActive || !activeWinId) {
      onReplayLimitChange(null);
      return;
    }
    onReplayLimitChange({ windowId: activeWinId, maxCmds: replayCount });
  }, [tab, replayActive, activeWinId, replayCount, onReplayLimitChange]);

  useEffect(() => {
    return () => {
      onReplayLimitChange(null);
      onHoverDrawRect(null);
    };
  }, [onReplayLimitChange, onHoverDrawRect]);

  const isRecentlyLive = (idx: number) => {
    const last = recentChangedFramesRef.current.get(idx);
    return last !== undefined && sampleCounterRef.current - last <= 18;
  };

  const liveMutatingCount = useMemo(() => {
    let n = 0;
    for (let i = 0; i < drawCmds.length; i++) {
      if (isRecentlyLive(i)) n++;
    }
    return n;
  }, [drawCmds, frameVersion]);

  const filteredDrawCmds = useMemo(() => {
    const q = drawSearch.trim().toLowerCase();
    return drawCmds.filter((c) => {
      if (kindFilter === "changed" && !isRecentlyLive(c.index)) return false;
      if (kindFilter === "Clip") {
        if (!["Clip", "Unclip", "WindowStart", "WindowEnd"].includes(c.kind)) return false;
      } else if (kindFilter === "Text") {
        if (c.kind !== "Text" && c.kind !== "BitmapText") return false;
      } else if (kindFilter !== "all" && kindFilter !== "changed" && c.kind !== kindFilter) {
        return false;
      }
      if (!q) return true;
      return (
        c.summary.toLowerCase().includes(q) ||
        c.kind.toLowerCase().includes(q) ||
        (c.owner_label?.toLowerCase().includes(q) ?? false) ||
        (c.bitmap_file?.toLowerCase().includes(q) ?? false) ||
        (c.bitmap_id?.toLowerCase().includes(q) ?? false)
      );
    });
  }, [drawCmds, kindFilter, drawSearch, frameVersion]);

  const selectedCmd =
    selectedCmdIdx !== null ? drawCmds.find((c) => c.index === selectedCmdIdx) ?? null : null;

  const scripts = useMemo(() => {
    void frameVersion;
    return client.scripts();
  }, [client, frameVersion]);

  const activeScriptId = selectedScript || scripts[0]?.id || "";
  const disassembly = useMemo(() => {
    if (tab !== "maki" || !activeScriptId) return "";
    return makiCodeView === "decompiled"
      ? client.decompileScript(activeScriptId)
      : client.disassembleScript(activeScriptId);
  }, [client, tab, activeScriptId, makiCodeView]);

  const logs = useMemo(() => {
    void frameVersion;
    void consoleTick;
    return client.consoleLogs();
  }, [client, frameVersion, consoleTick]);

  const errCount = summary.validation.filter((v) => v.severity === "error").length;
  const warnCount = summary.validation.filter((v) => v.severity === "warn").length;

  const selectAndReplayStep = (idx: number) => {
    const clamped = Math.max(0, Math.min(drawCmds.length - 1, idx));
    setSelectedCmdIdx(clamped);
    const cmd = drawCmds[clamped];
    if (cmd?.rect && activeWinId) {
      onHoverDrawRect({ windowId: activeWinId, rect: cmd.rect });
    } else {
      onHoverDrawRect(null);
    }
    if (replayActive) {
      setReplayCount(clamped + 1);
    }
  };

  return (
    <div className="h-full flex flex-col bg-[#0c0f15] overflow-hidden">
      {/* Top Sub-navigation */}
      <div className="h-9 px-2.5 bg-[#11151d] border-b border-[#222938] flex items-center gap-1 shrink-0">
        {[
          { id: "draw" as const, label: `Draw List (${drawCmds.length})`, icon: Layers },
          {
            id: "validate" as const,
            label: `Validator (${errCount + warnCount})`,
            icon: AlertTriangle,
          },
          { id: "maki" as const, label: `MAKI (${scripts.length})`, icon: Cpu },
          { id: "console" as const, label: `Console (${logs.length})`, icon: Terminal },
        ].map((t) => {
          const Icon = t.icon;
          const active = tab === t.id;
          return (
            <button
              key={t.id}
              type="button"
              onClick={() => setTab(t.id)}
              className={`flex items-center gap-1.5 px-2.5 py-1 rounded-md text-[12px] font-medium transition-colors ${
                active
                  ? "bg-[#1a3330] text-[#5ce0b8]"
                  : "text-slate-400 hover:text-slate-200 hover:bg-[#171d29]"
              }`}
            >
              <Icon className="w-3.5 h-3.5" />
              <span>{t.label}</span>
            </button>
          );
        })}

        {tab === "draw" && windows.length > 0 && (
          <div className="ml-auto flex items-center gap-1.5">
            <select
              value={activeWinId}
              onChange={(e) => setSelectedWinId(Number(e.target.value))}
              className="bg-[#0b0e14] border border-[#263044] rounded px-2 py-0.5 text-[11.5px] font-mono-code text-slate-200 outline-none"
            >
              {windows.map((w) => (
                <option key={w.id} value={w.id}>
                  {w.container} ({w.layout} · {w.width}×{w.height})
                </option>
              ))}
            </select>

            <button
              type="button"
              onClick={() => {
                if (!frozen) {
                  setFrozenCmds(liveCmds);
                  setFrozen(true);
                } else {
                  setFrozen(false);
                }
              }}
              title={frozen ? "Resume live frame capture" : "Freeze current frame to inspect draw calls"}
              className={`flex items-center gap-1 px-2 py-0.5 rounded text-[11.5px] font-medium border transition-colors ${
                frozen
                  ? "bg-amber-500/20 text-amber-200 border-amber-400/50"
                  : "bg-[#142a26] text-[#5ce0b8] border-[#295c52]"
              }`}
            >
              {frozen ? <Play className="w-3 h-3" /> : <Pause className="w-3 h-3" />}
              <span>{frozen ? "Frozen" : "Live"}</span>
            </button>

            <button
              type="button"
              onClick={() => setRawView((v) => !v)}
              className={`px-2 py-0.5 rounded text-[11px] font-mono-code border ${
                rawView
                  ? "bg-sky-500/15 text-sky-300 border-sky-500/35"
                  : "bg-[#151a24] text-slate-400 border-[#242c3c] hover:text-slate-200"
              }`}
            >
              {rawView ? "Raw JSON" : "Structured"}
            </button>

            <button
              type="button"
              onClick={async () => {
                await copyToClipboard(JSON.stringify(drawCmds, null, 2));
                onNotify(`Copied ${drawCmds.length} draw commands as JSON`);
              }}
              title="Copy full frame Draw List JSON"
              className="p-1 rounded hover:bg-[#1e2636] text-slate-400 hover:text-white"
            >
              <Copy className="w-3.5 h-3.5" />
            </button>
          </div>
        )}

        {tab === "console" && (
          <button
            type="button"
            onClick={() => {
              client.clearConsoleLogs();
              setConsoleTick((n) => n + 1);
            }}
            className="ml-auto flex items-center gap-1 px-2 py-0.5 rounded text-[11.5px] text-slate-400 hover:text-rose-300 hover:bg-[#1c2332]"
          >
            <Trash2 className="w-3 h-3" />
            <span>Clear</span>
          </button>
        )}
      </div>

      {/* DRAW LIST TAB: RenderDoc-style Live Frame Debugger */}
      {tab === "draw" && (
        <div className="flex-1 flex flex-col min-h-0 overflow-hidden">
          {/* Paint Replay Scrubber + Kind Filters Bar */}
          <div className="px-3 py-2 bg-[#10141c] border-b border-[#1e2534] space-y-2 shrink-0">
            {/* Paint Replay Scrubber Row */}
            <div className="flex flex-wrap items-center gap-2 text-[11.5px]">
              <button
                type="button"
                onClick={() => {
                  const next = !replayActive;
                  setReplayActive(next);
                  if (next) {
                    const startAt =
                      selectedCmdIdx !== null ? selectedCmdIdx + 1 : Math.max(1, drawCmds.length);
                    setReplayCount(startAt);
                    if (selectedCmdIdx === null && drawCmds.length > 0) {
                      setSelectedCmdIdx(drawCmds.length - 1);
                    }
                  }
                }}
                title="Render only commands 0..N on the live preview so you can watch the skin paint layer-by-layer"
                className={`flex items-center gap-1.5 px-2.5 py-1 rounded-md font-medium border transition-colors ${
                  replayActive
                    ? "bg-amber-500/20 text-amber-200 border-amber-400/50"
                    : "bg-[#161c28] text-slate-300 border-[#283246] hover:text-white"
                }`}
              >
                <StepForward className="w-3.5 h-3.5" />
                <span>Paint Replay</span>
              </button>

              {replayActive && drawCmds.length > 0 && (
                <div className="flex items-center gap-1.5 flex-1 min-w-[200px]">
                  <button
                    type="button"
                    onClick={() => {
                      const next = Math.max(1, replayCount - 1);
                      setReplayCount(next);
                      selectAndReplayStep(next - 1);
                    }}
                    title="Step back 1 draw call"
                    className="p-1 rounded bg-[#171e2b] hover:bg-[#222c40] text-slate-200"
                  >
                    <ChevronLeft className="w-3.5 h-3.5" />
                  </button>
                  <input
                    type="range"
                    min={1}
                    max={drawCmds.length}
                    value={Math.min(replayCount, drawCmds.length)}
                    onChange={(e) => {
                      const n = Number(e.target.value);
                      setReplayCount(n);
                      const cmd = drawCmds[n - 1];
                      setSelectedCmdIdx(n - 1);
                      if (cmd?.rect && activeWinId) {
                        onHoverDrawRect({ windowId: activeWinId, rect: cmd.rect });
                      } else {
                        onHoverDrawRect(null);
                      }
                    }}
                    className="flex-1 accent-amber-400"
                  />
                  <button
                    type="button"
                    onClick={() => {
                      const next = Math.min(drawCmds.length, replayCount + 1);
                      setReplayCount(next);
                      selectAndReplayStep(next - 1);
                    }}
                    title="Step forward 1 draw call"
                    className="p-1 rounded bg-[#171e2b] hover:bg-[#222c40] text-slate-200"
                  >
                    <ChevronRight className="w-3.5 h-3.5" />
                  </button>
                  <span className="font-mono-code text-[11px] text-amber-300 min-w-[66px] text-right">
                    {Math.min(replayCount, drawCmds.length)} / {drawCmds.length}
                  </span>
                </div>
              )}

              <div className="ml-auto flex items-center gap-2 text-[11px] font-mono-code">
                <span className="flex items-center gap-1 text-[#4ae3b5]">
                  <Activity className="w-3 h-3" />
                  {liveMutatingCount} active
                </span>
                <span className="text-slate-500">frame #{frameVersion}</span>
              </div>
            </div>

            {/* Filters + Search Row */}
            <div className="flex flex-wrap items-center gap-1.5">
              {(
                [
                  { id: "all", label: "All" },
                  { id: "changed", label: `Live (${liveMutatingCount})` },
                  { id: "Image", label: "Image" },
                  { id: "Pixels", label: "Pixels" },
                  { id: "Text", label: "Text" },
                  { id: "Fill", label: "Fill" },
                  { id: "Clip", label: "Clip/Mask" },
                ] as { id: KindFilter; label: string }[]
              ).map((f) => (
                <button
                  key={f.id}
                  type="button"
                  onClick={() => setKindFilter(f.id)}
                  className={`px-2 py-0.5 rounded text-[11px] font-medium transition-colors ${
                    kindFilter === f.id
                      ? f.id === "changed"
                        ? "bg-teal-500/20 text-[#5ce0b8] ring-1 ring-[#4ae3b5]/40"
                        : "bg-[#1f293a] text-slate-100"
                      : "text-slate-400 hover:text-slate-200 hover:bg-[#171d29]"
                  }`}
                >
                  {f.label}
                </button>
              ))}

              <div className="relative ml-auto min-w-[160px] flex-1 max-w-xs">
                <Search className="w-3 h-3 text-slate-500 absolute left-2 top-1/2 -translate-y-1/2" />
                <input
                  value={drawSearch}
                  onChange={(e) => setDrawSearch(e.target.value)}
                  placeholder="Filter bitmap, owner, text..."
                  className="w-full bg-[#0b0e14] border border-[#222a3a] focus:border-[#4ae3b5] rounded pl-6 pr-2 py-0.5 text-[11.5px] text-slate-200 outline-none"
                />
              </div>
            </div>
          </div>

          {/* Draw Commands List + Selected Command Inspector */}
          {rawView ? (
            <pre className="flex-1 overflow-auto p-3 text-[11px] font-mono-code text-slate-300 select-text">
              {JSON.stringify(filteredDrawCmds, null, 2)}
            </pre>
          ) : (
            <div className="flex-1 flex flex-col min-h-0 overflow-hidden">
              <div className="flex-1 overflow-y-auto p-2 space-y-0.5">
                {filteredDrawCmds.map((cmd) => {
                  const live = isRecentlyLive(cmd.index);
                  const selected = selectedCmdIdx === cmd.index;
                  const clippedOut = replayActive && cmd.index >= replayCount;
                  return (
                    <div
                      key={cmd.index}
                      onMouseEnter={() => {
                        if (cmd.rect && activeWinId) {
                          onHoverDrawRect({ windowId: activeWinId, rect: cmd.rect });
                        }
                      }}
                      onMouseLeave={() => {
                        if (selectedCmd?.rect && activeWinId) {
                          onHoverDrawRect({ windowId: activeWinId, rect: selectedCmd.rect });
                        } else {
                          onHoverDrawRect(null);
                        }
                      }}
                      onClick={() => selectAndReplayStep(cmd.index)}
                      style={{ paddingLeft: `${8 + cmd.clip_depth * 14}px` }}
                      className={`flex items-center gap-2 pr-2 py-1 rounded text-[11.5px] font-mono-code cursor-pointer transition-colors ${
                        selected
                          ? "bg-amber-500/20 ring-1 ring-amber-400/50 text-white"
                          : live
                            ? "bg-teal-500/[0.08] hover:bg-teal-500/15 text-slate-200"
                            : "hover:bg-[#17202e] text-slate-300"
                      } ${clippedOut ? "opacity-35" : ""}`}
                    >
                      <span className="w-7 text-right text-slate-600 shrink-0">#{cmd.index}</span>

                      <span
                        className={`w-[72px] shrink-0 px-1.5 py-0.5 rounded text-[10px] text-center ${
                          cmd.kind === "Image"
                            ? "bg-teal-500/15 text-teal-300"
                            : cmd.kind === "Text" || cmd.kind === "BitmapText"
                              ? "bg-amber-500/15 text-amber-300"
                              : cmd.kind === "Fill"
                                ? "bg-violet-500/15 text-violet-300"
                                : cmd.kind === "Pixels"
                                  ? "bg-sky-500/20 text-sky-300"
                                  : "bg-slate-700/40 text-slate-400"
                        }`}
                      >
                        {cmd.kind}
                      </span>

                      {cmd.color_hex && (
                        <span
                          className="w-3 h-3 rounded-sm border border-white/30 shrink-0"
                          style={{ backgroundColor: cmd.color_hex }}
                          title={cmd.color_hex}
                        />
                      )}

                      <span className="truncate flex-1">{cmd.summary}</span>

                      {cmd.bitmap_file_2x && (
                        <span
                          className="text-[9.5px] px-1 rounded bg-teal-500/20 text-teal-300 shrink-0"
                          title={`Walkit-only @2x HiDPI asset: ${cmd.bitmap_file_2x} (Winamp 5 uses 1x)`}
                        >
                          @2x
                        </span>
                      )}

                      {cmd.owner_label && (
                        <span className="text-[10px] text-sky-300/80 truncate max-w-[130px] shrink-0 hidden sm:inline">
                          {cmd.owner_label}
                        </span>
                      )}

                      {live && (
                        <span className="text-[9px] font-semibold uppercase px-1.5 py-0.5 rounded bg-[#163d36] text-[#5ce0b8] border border-[#2f7d6e] shrink-0">
                          LIVE
                        </span>
                      )}
                    </div>
                  );
                })}
                {filteredDrawCmds.length === 0 && (
                  <div className="text-center text-slate-500 py-8 text-[12px]">
                    No draw commands match the current filter.
                  </div>
                )}
              </div>

              {/* Selected Draw Call Inspector Drawer */}
              {selectedCmd && (
                <div className="border-t border-[#263044] bg-[#11151d] p-3 space-y-2 shrink-0">
                  <div className="flex flex-wrap items-center gap-2">
                    <span className="font-mono-code text-[12px] font-semibold text-amber-300">
                      DrawCmd #{selectedCmd.index} · {selectedCmd.kind}
                    </span>
                    {selectedCmd.owner_label && (
                      <span className="text-[11px] font-mono-code px-1.5 py-0.5 rounded bg-sky-500/15 text-sky-300">
                        {selectedCmd.owner_label}
                      </span>
                    )}
                    {isRecentlyLive(selectedCmd.index) && (
                      <span className="text-[10px] font-mono-code px-1.5 py-0.5 rounded bg-teal-500/20 text-[#5ce0b8]">
                        Mutating live
                      </span>
                    )}

                    <div className="ml-auto flex items-center gap-1.5">
                      {selectedCmd.bitmap_file && (
                        <button
                          type="button"
                          onClick={() =>
                            onPaintAsset(
                              selectedCmd.bitmap_file!,
                              selectedCmd.bitmap_id ?? undefined
                            )
                          }
                          className="flex items-center gap-1 px-2 py-1 rounded bg-[#1a433b] hover:bg-[#22584d] border border-[#368875] text-[#e6fff7] text-[11px] font-medium"
                        >
                          <Paintbrush className="w-3 h-3" />
                          <span>Paint {selectedCmd.bitmap_file}</span>
                        </button>
                      )}
                      {selectedCmd.owner_obj_id !== null && activeWinId > 0 && (
                        <button
                          type="button"
                          onClick={() =>
                            onInspectObject(activeWinId, selectedCmd.owner_obj_id!)
                          }
                          className="flex items-center gap-1 px-2 py-1 rounded bg-[#1a2434] hover:bg-[#233146] border border-[#31415c] text-sky-300 text-[11px]"
                        >
                          <Crosshair className="w-3 h-3" />
                          <span>Inspect Owner</span>
                        </button>
                      )}
                      <button
                        type="button"
                        onClick={async () => {
                          await copyToClipboard(JSON.stringify(selectedCmd, null, 2));
                          onNotify(`Copied DrawCmd #${selectedCmd.index}`);
                        }}
                        className="p-1 rounded hover:bg-[#1e2636] text-slate-400 hover:text-white"
                        title="Copy DrawCmd JSON"
                      >
                        <Copy className="w-3.5 h-3.5" />
                      </button>
                    </div>
                  </div>

                  <div className="grid grid-cols-2 md:grid-cols-4 gap-2 text-[11px] font-mono-code">
                    {selectedCmd.rect && (
                      <div className="bg-[#0b0e14] border border-[#202736] rounded px-2 py-1">
                        <div className="text-slate-500 text-[10px]">Destination</div>
                        <div className="text-slate-200">
                          ({selectedCmd.rect.left}, {selectedCmd.rect.top}) ·{" "}
                          {selectedCmd.rect.width}×{selectedCmd.rect.height}
                        </div>
                      </div>
                    )}
                    {selectedCmd.src_rect && (
                      <div className="bg-[#0b0e14] border border-[#202736] rounded px-2 py-1">
                        <div className="text-slate-500 text-[10px]">Source Crop</div>
                        <div className="text-slate-200">
                          ({selectedCmd.src_rect.left}, {selectedCmd.src_rect.top}) ·{" "}
                          {selectedCmd.src_rect.width}×{selectedCmd.src_rect.height}
                        </div>
                      </div>
                    )}
                    {selectedCmd.alpha !== null && (
                      <div className="bg-[#0b0e14] border border-[#202736] rounded px-2 py-1">
                        <div className="text-slate-500 text-[10px]">Alpha / Filter</div>
                        <div className="text-slate-200">
                          a={selectedCmd.alpha}
                          {selectedCmd.smooth !== null
                            ? selectedCmd.smooth
                              ? " · smooth"
                              : " · nearest"
                            : ""}
                        </div>
                      </div>
                    )}
                    {selectedCmd.gamma && (
                      <div className="bg-[#0b0e14] border border-[#202736] rounded px-2 py-1">
                        <div className="text-slate-500 text-[10px]">Gamma Tint</div>
                        <div className="text-amber-200">{selectedCmd.gamma}</div>
                      </div>
                    )}
                    {selectedCmd.color_hex && (
                      <div className="bg-[#0b0e14] border border-[#202736] rounded px-2 py-1 flex items-center gap-2">
                        <span
                          className="w-4 h-4 rounded border border-white/30 shrink-0"
                          style={{ backgroundColor: selectedCmd.color_hex }}
                        />
                        <div>
                          <div className="text-slate-500 text-[10px]">Color</div>
                          <div className="text-slate-200">{selectedCmd.color_hex}</div>
                        </div>
                      </div>
                    )}
                    {selectedCmd.pixel_hash !== null && (
                      <div className="bg-[#0b0e14] border border-[#202736] rounded px-2 py-1">
                        <div className="text-slate-500 text-[10px]">Buffer Checksum</div>
                        <div className="text-sky-300">
                          0x{selectedCmd.pixel_hash.toString(16).toUpperCase().padStart(8, "0")}
                        </div>
                      </div>
                    )}
                    {selectedCmd.text !== null && (
                      <div className="bg-[#0b0e14] border border-[#202736] rounded px-2 py-1 col-span-2">
                        <div className="text-slate-500 text-[10px]">
                          Text{selectedCmd.scroll ? ` (scroll=${selectedCmd.scroll}px)` : ""}
                        </div>
                        <div className="text-amber-200 truncate">"{selectedCmd.text}"</div>
                      </div>
                    )}
                  </div>
                </div>
              )}
            </div>
          )}
        </div>
      )}

      {/* VALIDATOR / MAKI / CONSOLE TABS */}
      {tab !== "draw" && (
        <div className="flex-1 overflow-y-auto p-3">
          {tab === "validate" && (
            <div className="space-y-2 max-w-3xl">
              {summary.build_error && (
                <div className="p-3 rounded-lg bg-rose-500/10 border border-rose-500/40 flex items-start gap-2.5 text-[12.5px] text-rose-200">
                  <XCircle className="w-4 h-4 text-rose-400 shrink-0 mt-0.5" />
                  <div>
                    <div className="font-semibold">Build / Compile Error</div>
                    <div className="font-mono-code text-[11.5px] mt-0.5">{summary.build_error}</div>
                  </div>
                </div>
              )}

              {summary.validation.map((issue, idx) => (
                <div
                  key={`${issue.file}-${idx}`}
                  className={`p-2.5 rounded-lg border flex items-start gap-2.5 text-[12px] ${
                    issue.severity === "error"
                      ? "bg-rose-500/10 border-rose-500/35 text-rose-200"
                      : issue.severity === "warn"
                        ? "bg-amber-500/10 border-amber-500/30 text-amber-200"
                        : "bg-teal-500/10 border-teal-500/30 text-teal-200"
                  }`}
                >
                  {issue.severity === "error" ? (
                    <XCircle className="w-4 h-4 text-rose-400 shrink-0 mt-0.5" />
                  ) : issue.severity === "warn" ? (
                    <AlertTriangle className="w-4 h-4 text-amber-400 shrink-0 mt-0.5" />
                  ) : (
                    <CheckCircle2 className="w-4 h-4 text-teal-400 shrink-0 mt-0.5" />
                  )}
                  <div className="flex-1 min-w-0">
                    {issue.file && issue.severity !== "ok" && (
                      <button
                        type="button"
                        onClick={() => onOpenFile(issue.file, issue.line ?? undefined)}
                        className="font-mono-code text-[11.5px] underline decoration-dotted hover:text-white mb-0.5 block"
                      >
                        {issue.file}
                        {issue.line ? `:${issue.line}` : ""}
                      </button>
                    )}
                    <div className="text-slate-200">{issue.message}</div>
                  </div>
                </div>
              ))}

              {summary.unknown_objects.length > 0 && (
                <div className="pt-2 space-y-1.5">
                  <div className="text-[11px] font-semibold uppercase tracking-wider text-slate-500">
                    Unknown / Unimplemented XML Objects ({summary.unknown_objects.length})
                  </div>
                  <div className="bg-[#11151d] border border-[#222a3a] rounded-lg p-2.5 font-mono-code text-[11.5px] text-slate-400 space-y-1">
                    {summary.unknown_objects.map((u, i) => (
                      <div key={i}>{u}</div>
                    ))}
                  </div>
                </div>
              )}
            </div>
          )}

          {tab === "maki" && (
            <div className="h-full flex flex-col gap-3">
              {scripts.length === 0 ? (
                <div className="text-[12.5px] text-slate-500 p-6 text-center">
                  No loaded MAKI scripts in this skin.
                </div>
              ) : (
                <>
                  <div className="flex flex-wrap gap-1.5">
                    {scripts.map((s) => (
                      <button
                        key={s.script_index}
                        type="button"
                        onClick={() => setSelectedScript(s.id)}
                        className={`px-2.5 py-1 rounded-md text-[11.5px] font-mono-code border ${
                          activeScriptId === s.id
                            ? "bg-[#1a3330] text-[#5ce0b8] border-[#347a6c]"
                            : "bg-[#141923] text-slate-400 border-[#242d3e] hover:text-slate-200"
                        }`}
                      >
                        {s.id} ({s.instruction_count} ops)
                      </button>
                    ))}
                  </div>

                  {(() => {
                    const sc = scripts.find((x) => x.id === activeScriptId) || scripts[0];
                    return (
                      <div className="grid grid-cols-1 xl:grid-cols-2 gap-3 flex-1 min-h-0">
                        <div className="space-y-3 overflow-y-auto">
                          <div className="bg-[#11151d] border border-[#222a3a] rounded-lg p-3 space-y-1.5">
                            <div className="text-[11px] font-semibold uppercase tracking-wider text-slate-500">
                              Event Bindings ({sc.bindings.length})
                            </div>
                            {sc.bindings.map((b, i) => (
                              <div
                                key={i}
                                className="text-[11.5px] font-mono-code text-slate-300 flex items-center justify-between gap-2"
                              >
                                <span>
                                  <span className="text-sky-300">{b.class_name}</span>.
                                  <span className="text-amber-300">{b.event_name}</span>
                                  {b.bound_obj_xml_id ? ` (${b.bound_obj_xml_id})` : ""}
                                </span>
                                <span className="text-slate-500">@op {b.code_index}</span>
                              </div>
                            ))}
                          </div>

                          <div className="bg-[#11151d] border border-[#222a3a] rounded-lg p-3 space-y-1">
                            <div className="text-[11px] font-semibold uppercase tracking-wider text-slate-500">
                              Live Globals ({sc.globals.length})
                            </div>
                            <div className="max-h-64 overflow-y-auto space-y-1">
                              {sc.globals.map((g) => (
                                <div
                                  key={g.index}
                                  className="text-[11px] font-mono-code flex items-center gap-2"
                                >
                                  <span className="text-slate-600 w-7">v{g.index}</span>
                                  <span className="text-sky-300 w-24 truncate">{g.type_name}</span>
                                  <span className="text-amber-200 truncate">{g.value}</span>
                                </div>
                              ))}
                            </div>
                          </div>
                        </div>

                        <div className="bg-[#11151d] border border-[#222a3a] rounded-lg p-3 flex flex-col min-h-[260px]">
                          <div className="flex items-center justify-between gap-2 mb-2">
                            <div className="text-[11px] font-semibold uppercase tracking-wider text-slate-500">
                              {makiCodeView === "decompiled"
                                ? "Decompiled MAKI (.m)"
                                : "Bytecode Disassembly"}
                            </div>
                            <div className="flex items-center bg-[#0b0e14] border border-[#222a3a] rounded p-0.5 text-[10.5px]">
                              <button
                                type="button"
                                onClick={() => setMakiCodeView("decompiled")}
                                className={`px-2 py-0.5 rounded ${
                                  makiCodeView === "decompiled"
                                    ? "bg-[#1a3a35] text-[#6bf0c6]"
                                    : "text-slate-400 hover:text-slate-200"
                                }`}
                              >
                                Decompiled
                              </button>
                              <button
                                type="button"
                                onClick={() => setMakiCodeView("bytecode")}
                                className={`px-2 py-0.5 rounded ${
                                  makiCodeView === "bytecode"
                                    ? "bg-[#1a2b40] text-sky-300"
                                    : "text-slate-400 hover:text-slate-200"
                                }`}
                              >
                                Bytecode
                              </button>
                            </div>
                          </div>
                          <pre className="flex-1 overflow-auto text-[11px] font-mono-code text-slate-300 leading-relaxed whitespace-pre">
                            {disassembly}
                          </pre>
                        </div>
                      </div>
                    );
                  })()}
                </>
              )}
            </div>
          )}

          {tab === "console" && (
            <div className="space-y-1 font-mono-code text-[11.5px]">
              {logs.length === 0 ? (
                <div className="text-slate-500 text-center py-6">No runtime logs yet.</div>
              ) : (
                logs.map((entry, idx) => (
                  <div key={idx} className="flex items-start gap-2 py-0.5 border-b border-[#161c27]">
                    <span
                      className={`uppercase text-[10px] px-1.5 py-0.5 rounded shrink-0 ${
                        entry.kind === "err"
                          ? "bg-rose-500/20 text-rose-300"
                          : entry.kind === "maki"
                            ? "bg-amber-500/15 text-amber-300"
                            : "bg-teal-500/15 text-teal-300"
                      }`}
                    >
                      {entry.kind}
                    </span>
                    <span className="text-slate-300 break-all">{entry.message}</span>
                  </div>
                ))
              )}
            </div>
          )}
        </div>
      )}
    </div>
  );
};
