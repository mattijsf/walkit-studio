// SPDX-License-Identifier: GPL-3.0-or-later

import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  Box,
  ChevronDown,
  Code2,
  Copy,
  Crosshair,
  Eye,
  EyeOff,
  BookOpen,
  Hand,
  Layers,
  Maximize2,
  Minimize2,
  MousePointer,
  Paintbrush,
  Sparkles,
  X,
  ZoomIn,
  ZoomOut,
} from "lucide-react";
import type { StudioClient } from "../lib/engine";
import { MOD_KEY, copyToClipboard, loadUiPrefs, patchUiPrefs } from "../lib/session";
import { useViewportGestures } from "../lib/useViewportGestures";
import type {
  ContainerInfo,
  HitCandidate,
  ObjectInspection,
  ProjectSummary,
  Rect,
  StageBackdrop,
  TreeNode,
  WindowInfo,
} from "../types/studio";

interface StageCanvasProps {
  client: StudioClient;
  summary: ProjectSummary;
  windows: WindowInfo[];
  windowTrees: Record<number, TreeNode | null>;
  densityScale: 1 | 2;
  onDensityChange: (s: 1 | 2) => void;
  pickMode: boolean;
  onPickModeChange: (v: boolean) => void;
  showBounds: boolean;
  onShowBoundsChange: (v: boolean) => void;
  hideMain: boolean;
  onToggleHideMain: () => void;
  selectedObj: { windowId: number; objId: number } | null;
  hoveredObj: { windowId: number; objId: number } | null;
  highlightDrawRect: { windowId: number; rect: Rect } | null;
  replayLimit?: { windowId: number; maxCmds: number } | null;
  onSelectObject: (inspection: ObjectInspection | null) => void;
  onHoverObject: (hit: { windowId: number; objId: number } | null) => void;
  onToggleContainer: (container: ContainerInfo) => void;
  onSetWindowLayout: (windowId: number, layout: string) => void;
  onToggleShadeAll: () => void;
  onPaintAsset: (file: string, zoneId?: string) => void;
  onJumpToCode: (file: string, line?: number) => void;
  onOpenDocsTarget: (kind: "xml" | "classic" | "maki", target: string, zoneId?: string) => void;
  onNotify: (msg: string) => void;
  frameVersion: number;
  compact?: boolean;
}

const BACKDROP_CLASS: Record<StageBackdrop, string> = {
  dots: "canvas-backdrop-dots",
  checker: "canvas-backdrop-checker",
  black: "canvas-backdrop-black",
  light: "canvas-backdrop-light",
  desktop: "canvas-backdrop-desktop",
};

function findNodeInTree(node: TreeNode | null | undefined, objId: number): TreeNode | null {
  if (!node) return null;
  if (node.obj_id === objId) return node;
  for (const ch of node.children) {
    const found = findNodeInTree(ch, objId);
    if (found) return found;
  }
  return null;
}

function collectLeafRects(node: TreeNode | null | undefined, out: TreeNode[] = []): TreeNode[] {
  if (!node || !node.visible) return out;
  if (node.children.length === 0 || node.is_classic_part) {
    out.push(node);
  }
  for (const ch of node.children) {
    collectLeafRects(ch, out);
  }
  return out;
}

function classicFriendlyName(cid: string): string {
  const lc = cid.toLowerCase();
  if (lc === "main") return "Main";
  if (lc === "eq" || lc === "equalizer") return "EQ";
  if (lc === "pledit" || lc === "playlist") return "Playlist";
  if (lc === "ml" || lc === "library") return "Library";
  if (lc === "video") return "Video";
  if (lc === "avs") return "AVS";
  if (lc === "gen" || lc === "generic") return "Gen";
  return cid;
}

export const StageCanvas: React.FC<StageCanvasProps> = ({
  client,
  summary,
  windows,
  windowTrees,
  densityScale,
  onDensityChange,
  pickMode,
  onPickModeChange,
  showBounds,
  onShowBoundsChange,
  hideMain,
  onToggleHideMain,
  selectedObj,
  hoveredObj,
  highlightDrawRect,
  replayLimit,
  onSelectObject,
  onHoverObject,
  onToggleContainer,
  onSetWindowLayout,
  onToggleShadeAll,
  onPaintAsset,
  onJumpToCode,
  onOpenDocsTarget,
  onNotify,
  frameVersion,
  compact = false,
}) => {
  const [zoom, setZoom] = useState(() => {
    const prefs = loadUiPrefs();
    const savedZoom = compact ? prefs.stageCompactZoom : prefs.stageZoom;
    if (typeof savedZoom === "number" && savedZoom >= 0.5 && savedZoom <= 16) {
      return savedZoom;
    }
    if (compact) return 1;
    if (typeof window !== "undefined" && window.innerWidth < 768) return 1;
    return summary.is_classic ? 1.5 : 2;
  });
  const [pan, setPan] = useState({ x: 0, y: 0 });
  const [backdrop, setBackdrop] = useState<StageBackdrop>(() => {
    const saved = loadUiPrefs().stageBackdrop;
    return saved && saved in BACKDROP_CLASS ? saved : "dots";
  });

  useEffect(() => {
    patchUiPrefs(compact ? { stageCompactZoom: zoom } : { stageZoom: zoom });
  }, [zoom, compact]);

  useEffect(() => {
    patchUiPrefs({ stageBackdrop: backdrop });
  }, [backdrop]);
  const [spacePanning, setSpacePanning] = useState(false);
  const [altInspect, setAltInspect] = useState(false);
  const [ctxMenu, setCtxMenu] = useState<{
    x: number;
    y: number;
    windowId: number;
    inspection: ObjectInspection;
    hits: HitCandidate[];
  } | null>(null);
  const [pickStack, setPickStack] = useState<{
    windowId: number;
    x: number;
    y: number;
    hits: HitCandidate[];
  } | null>(null);
  const [stackMenuOpen, setStackMenuOpen] = useState(false);
  const [hoverCount, setHoverCount] = useState<{ windowId: number; count: number } | null>(null);

  const { viewportEl, setViewportRef } = useViewportGestures({
    minZoom: 0.5,
    maxZoom: 16,
    zoom,
    setZoom,
    pan,
    setPan,
    allowWheelPan: !compact,
  });
  const canvasMapRef = useRef<Map<number, HTMLCanvasElement>>(new Map());
  const draggingPanRef = useRef<{
    startX: number;
    startY: number;
    origX: number;
    origY: number;
  } | null>(null);
  const activePointerWinRef = useRef<number | null>(null);
  const onSelectObjectRef = useRef(onSelectObject);
  onSelectObjectRef.current = onSelectObject;
  const selectedObjRef = useRef(selectedObj);
  selectedObjRef.current = selectedObj;

  // Sync keyboard modifiers (Space to pan, Alt for quick pick-inspect, Escape to clear selection)
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (
        e.target instanceof HTMLInputElement ||
        e.target instanceof HTMLTextAreaElement ||
        (e.target as HTMLElement)?.isContentEditable
      ) {
        return;
      }
      if (e.code === "Space" && !e.repeat) setSpacePanning(true);
      if (e.key === "Alt") setAltInspect(true);
      if (e.key === "Escape") {
        setCtxMenu(null);
        setStackMenuOpen(false);
        if (selectedObjRef.current) {
          onSelectObjectRef.current(null);
        }
      }
    };
    const onKeyUp = (e: KeyboardEvent) => {
      if (e.code === "Space") setSpacePanning(false);
      if (e.key === "Alt") setAltInspect(false);
    };
    const onBlur = () => {
      setSpacePanning(false);
      setAltInspect(false);
    };
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("keyup", onKeyUp);
    window.addEventListener("blur", onBlur);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("keyup", onKeyUp);
      window.removeEventListener("blur", onBlur);
    };
  }, []);

  // Visible windows respecting hideMain toggle; separate transient notifier toasts
  const visibleWindows = useMemo(
    () => windows.filter((w) => !(hideMain && w.is_main)),
    [windows, hideMain]
  );
  const isToastWindow = useCallback(
    (w: WindowInfo) => !summary.is_classic && w.container.toLowerCase().includes("notifier"),
    [summary.is_classic]
  );
  const stageWindows = useMemo(
    () => visibleWindows.filter((w) => !isToastWindow(w)),
    [visibleWindows, isToastWindow]
  );
  const toastWindows = useMemo(
    () => visibleWindows.filter((w) => isToastWindow(w)),
    [visibleWindows, isToastWindow]
  );

  // Blit rendered frames from WASM onto each window's <canvas>
  const drawAllWindows = useCallback(() => {
    const effScale = summary.is_classic ? 1 : densityScale;
    for (const win of visibleWindows) {
      const canvas = canvasMapRef.current.get(win.id);
      if (!canvas) continue;
      const frame =
        replayLimit && replayLimit.windowId === win.id
          ? client.renderWindowFrameUpTo(win.id, effScale, replayLimit.maxCmds)
          : client.renderWindowFrame(win.id, effScale);
      if (!frame) continue;
      if (canvas.width !== frame.width || canvas.height !== frame.height) {
        canvas.width = frame.width;
        canvas.height = frame.height;
      }
      const ctx = canvas.getContext("2d");
      if (!ctx) continue;
      const copy = new Uint8ClampedArray(frame.rgba);
      const imgData = new ImageData(copy, frame.width, frame.height);
      ctx.putImageData(imgData, 0, 0);
    }
  }, [client, visibleWindows, densityScale, summary.is_classic, replayLimit]);

  useEffect(() => {
    drawAllWindows();
  }, [drawAllWindows, frameVersion]);

  useEffect(() => {
    if (!selectedObj) {
      setPickStack(null);
      setStackMenuOpen(false);
    }
  }, [selectedObj]);

  const effectivePick = pickMode || altInspect;

  const toSkinCoords = (canvas: HTMLCanvasElement, clientX: number, clientY: number, win: WindowInfo) => {
    const rect = canvas.getBoundingClientRect();
    const x = Math.floor(((clientX - rect.left) / rect.width) * win.width);
    const y = Math.floor(((clientY - rect.top) / rect.height) * win.height);
    return {
      x: Math.max(0, Math.min(win.width - 1, x)),
      y: Math.max(0, Math.min(win.height - 1, y)),
    };
  };

  const formatCandidateLabel = (c: HitCandidate) =>
    c.classic_zone_label || c.id || `<${c.tag}>`;

  const openContextForHit = (win: WindowInfo, x: number, y: number, clientX: number, clientY: number) => {
    const hits = client.hitTestAll(win.id, x, y);
    if (hits.length === 0) return;
    const preferred =
      selectedObj &&
      selectedObj.windowId === win.id &&
      hits.some((h) => h.obj_id === selectedObj.objId)
        ? selectedObj.objId
        : hits[0].obj_id;
    const inspection = client.inspectObject(win.id, preferred) || client.hitTest(win.id, x, y);
    if (inspection) {
      onSelectObject(inspection);
      setPickStack({ windowId: win.id, x, y, hits });
      setStackMenuOpen(false);
      setCtxMenu({ x: clientX, y: clientY, windowId: win.id, inspection, hits });
    }
  };

  const resetView = () => {
    setZoom(compact ? 1 : 2);
    setPan({ x: 0, y: 0 });
  };

  const anyShadeable = windows.some((w) =>
    w.layouts.some((l) => l.toLowerCase().includes("shade"))
  );
  const allShaded =
    anyShadeable &&
    windows
      .filter((w) => w.layouts.some((l) => l.toLowerCase().includes("shade")))
      .every((w) => w.layout.toLowerCase().includes("shade"));

  const renderWindowCard = (win: WindowInfo, cardZoom: number, isToast = false) => {
    const tree = windowTrees[win.id];
    const hoveredNode =
      hoveredObj && hoveredObj.windowId === win.id
        ? findNodeInTree(tree, hoveredObj.objId)
        : null;
    const selectedNode =
      selectedObj && selectedObj.windowId === win.id
        ? findNodeInTree(tree, selectedObj.objId)
        : null;
    const activeStack =
      selectedNode &&
      pickStack &&
      pickStack.windowId === win.id &&
      pickStack.hits.length > 1 &&
      pickStack.hits.some((h) => h.obj_id === selectedNode.obj_id)
        ? pickStack
        : null;
    const activeStackIdx = activeStack
      ? activeStack.hits.findIndex((h) => h.obj_id === selectedNode!.obj_id)
      : -1;
    const allLeaves = showBounds ? collectLeafRects(tree) : [];
    const dispW = Math.max(1, Math.round(win.width * cardZoom));
    const dispH = Math.max(1, Math.round(win.height * cardZoom));
    const shadeLayout = win.layouts.find((l) => l.toLowerCase().includes("shade"));
    const normalLayout =
      win.layouts.find((l) => l.toLowerCase().includes("normal")) || win.layouts[0];
    const isShaded = win.layout.toLowerCase().includes("shade");

    return (
      <div
        key={win.id}
        data-stage-card=""
        className={`flex flex-col ${isToast ? "items-end pointer-events-auto" : "items-start"} gap-1`}
      >
        {/* Floating Per-Window Chrome Header */}
        <div className="flex items-center gap-1.5 text-[11px] px-1.5 py-0.5 rounded-md bg-[#10141c]/90 border border-[#232b3c]/90 backdrop-blur-sm text-slate-300 shadow">
          <span className="font-semibold text-[#5ce0b8]">
            {summary.is_classic ? classicFriendlyName(win.container) : win.container}
          </span>
          <span className="font-mono-code text-slate-500">
            {win.width}×{win.height}
          </span>
          {replayLimit && replayLimit.windowId === win.id && (
            <span className="px-1.5 py-0 rounded bg-amber-500/20 text-amber-300 border border-amber-500/40 font-mono-code text-[10px]">
              Replay 0..{Math.max(0, replayLimit.maxCmds - 1)}
            </span>
          )}
          {win.layouts.length > 1 && shadeLayout && normalLayout && (
            <button
              type="button"
              onClick={() =>
                onSetWindowLayout(win.id, isShaded ? normalLayout : shadeLayout)
              }
              className="px-1.5 py-0 rounded bg-[#1b2232] hover:bg-[#242e42] text-[10px] text-slate-300"
              title="Switch between Normal and Shade layout"
            >
              {isShaded ? "Normal" : "Shade"}
            </button>
          )}
          {win.layouts.length > 1 && !shadeLayout && (
            <select
              value={win.layout}
              onChange={(e) => onSetWindowLayout(win.id, e.target.value)}
              className="bg-[#182030] text-[10px] text-slate-200 rounded px-1 py-0 outline-none border border-[#2a3448]"
            >
              {win.layouts.map((l) => (
                <option key={l} value={l}>
                  {l}
                </option>
              ))}
            </select>
          )}
          <button
            type="button"
            onClick={() => {
              if (win.is_main) {
                onToggleHideMain();
              } else {
                const c = summary.containers.find(
                  (x) => x.id.toLowerCase() === win.container.toLowerCase()
                );
                if (c) onToggleContainer(c);
              }
            }}
            title="Hide this window"
            className="ml-0.5 text-slate-500 hover:text-rose-300"
          >
            <X className="w-3 h-3" />
          </button>
        </div>

        {/* Live Skin Canvas + Vector Overlay */}
        <div
          style={{ width: dispW, height: dispH }}
          className="relative shadow-[0_14px_45px_rgba(0,0,0,0.6)] ring-1 ring-white/10"
        >
          <canvas
            ref={(el) => {
              if (el) canvasMapRef.current.set(win.id, el);
              else canvasMapRef.current.delete(win.id);
            }}
            style={{ width: dispW, height: dispH }}
            className={`block pixelated ${
              spacePanning
                ? "cursor-grab"
                : effectivePick
                  ? "cursor-crosshair"
                  : "cursor-default"
            }`}
            onMouseDown={(e) => {
              if (spacePanning) return;
              const canvas = e.currentTarget;
              const pt = toSkinCoords(canvas, e.clientX, e.clientY, win);
              if (e.button === 1) {
                e.preventDefault();
                openContextForHit(win, pt.x, pt.y, e.clientX, e.clientY);
                return;
              }
              if (e.button !== 0) return;
              if (effectivePick) {
                const hits = client.hitTestAll(win.id, pt.x, pt.y);
                if (hits.length === 0) {
                  setPickStack(null);
                  setStackMenuOpen(false);
                  onSelectObject(null);
                } else {
                  let target = hits[0];
                  if (
                    pickStack &&
                    pickStack.windowId === win.id &&
                    Math.hypot(pickStack.x - pt.x, pickStack.y - pt.y) <= 4 &&
                    selectedObj &&
                    selectedObj.windowId === win.id &&
                    hits.length > 1
                  ) {
                    const curIdx = hits.findIndex((h) => h.obj_id === selectedObj.objId);
                    if (curIdx >= 0) {
                      target = hits[(curIdx + 1) % hits.length];
                    }
                  }
                  setPickStack({ windowId: win.id, x: pt.x, y: pt.y, hits });
                  setStackMenuOpen(false);
                  onSelectObject(client.inspectObject(win.id, target.obj_id));
                }
              } else {
                activePointerWinRef.current = win.id;
                client.pointerDown(win.id, pt.x, pt.y);
                drawAllWindows();
              }
            }}
            onMouseMove={(e) => {
              if (spacePanning || draggingPanRef.current) return;
              const canvas = e.currentTarget;
              const pt = toSkinCoords(canvas, e.clientX, e.clientY, win);
              if (effectivePick) {
                const hits = client.hitTestAll(win.id, pt.x, pt.y);
                if (hits.length > 0) {
                  onHoverObject({ windowId: win.id, objId: hits[0].obj_id });
                  setHoverCount({ windowId: win.id, count: hits.length });
                } else {
                  onHoverObject(null);
                  setHoverCount(null);
                }
              } else if (activePointerWinRef.current === win.id) {
                client.pointerMove(win.id, pt.x, pt.y);
                drawAllWindows();
              } else {
                client.pointerHover(win.id, pt.x, pt.y);
              }
            }}
            onMouseUp={(e) => {
              if (activePointerWinRef.current === win.id && !effectivePick) {
                const pt = toSkinCoords(e.currentTarget, e.clientX, e.clientY, win);
                client.pointerUp(win.id, pt.x, pt.y);
                activePointerWinRef.current = null;
                drawAllWindows();
              }
            }}
            onDoubleClick={(e) => {
              if (effectivePick || spacePanning) return;
              const pt = toSkinCoords(e.currentTarget, e.clientX, e.clientY, win);
              client.doubleTap(win.id, pt.x, pt.y);
              drawAllWindows();
            }}
            onMouseLeave={() => {
              if (effectivePick) {
                onHoverObject(null);
                setHoverCount(null);
              }
            }}
            onContextMenu={(e) => {
              e.preventDefault();
              const pt = toSkinCoords(e.currentTarget, e.clientX, e.clientY, win);
              openContextForHit(win, pt.x, pt.y, e.clientX, e.clientY);
            }}
          />

          {/* Bounds Wireframe Layer */}
          {showBounds && (
            <div className="pointer-events-none absolute inset-0 overflow-hidden">
              {allLeaves.map((n) => (
                <div
                  key={n.obj_id}
                  style={{
                    left: n.rect.left * cardZoom,
                    top: n.rect.top * cardZoom,
                    width: Math.max(1, n.rect.width * cardZoom),
                    height: Math.max(1, n.rect.height * cardZoom),
                  }}
                  className="absolute border border-sky-400/35 bg-sky-400/[0.03]"
                />
              ))}
            </div>
          )}

          {/* Draw Command Debug Highlight */}
          {highlightDrawRect && highlightDrawRect.windowId === win.id && (
            <div
              style={{
                left: highlightDrawRect.rect.left * cardZoom,
                top: highlightDrawRect.rect.top * cardZoom,
                width: Math.max(2, highlightDrawRect.rect.width * cardZoom),
                height: Math.max(2, highlightDrawRect.rect.height * cardZoom),
              }}
              className="pointer-events-none absolute border-2 border-amber-400 bg-amber-400/20 z-20"
            />
          )}

          {/* Hovered Element Box */}
          {hoveredNode && (() => {
            const boxLeft = hoveredNode.rect.left * cardZoom;
            const boxTop = hoveredNode.rect.top * cardZoom;
            const boxW = Math.max(2, hoveredNode.rect.width * cardZoom);
            const boxH = Math.max(2, hoveredNode.rect.height * cardZoom);
            const alignRight = boxLeft + boxW / 2 > dispW / 2;
            const placeBelow = boxTop < 22;
            const maxPillW = Math.max(
              96,
              Math.floor(alignRight ? Math.min(dispW, boxLeft + boxW) : dispW - boxLeft)
            );
            return (
              <div
                style={{
                  left: boxLeft,
                  top: boxTop,
                  width: boxW,
                  height: boxH,
                }}
                className="pointer-events-none absolute border border-[#4ae3b5] bg-[#4ae3b5]/15 z-20"
              >
                <div
                  style={{ maxWidth: maxPillW }}
                  className={`absolute ${placeBelow ? "top-full mt-0.5" : "-top-5"} ${
                    alignRight ? "right-0" : "left-0"
                  } inline-flex items-center whitespace-nowrap bg-[#0d141c] border border-[#4ae3b5]/70 text-[#6bf0c6] text-[10px] font-mono-code px-1.5 py-0.5 rounded shadow-lg`}
                >
                  <span className="truncate">
                    {hoveredNode.id || hoveredNode.tag} · {hoveredNode.rect.width}×
                    {hoveredNode.rect.height}
                  </span>
                  {hoverCount && hoverCount.windowId === win.id && hoverCount.count > 1 && (
                    <span className="ml-1.5 text-slate-400 shrink-0">
                      +{hoverCount.count - 1}
                    </span>
                  )}
                </div>
              </div>
            );
          })()}

          {/* Selected Element Box */}
          {selectedNode && (() => {
            const boxLeft = selectedNode.rect.left * cardZoom;
            const boxTop = selectedNode.rect.top * cardZoom;
            const boxW = Math.max(2, selectedNode.rect.width * cardZoom);
            const boxH = Math.max(2, selectedNode.rect.height * cardZoom);
            const alignRight = boxLeft + boxW / 2 > dispW / 2;
            const placeAbove = boxTop + boxH > dispH - 24;
            const maxPillW = Math.max(
              140,
              Math.floor(alignRight ? Math.min(dispW, boxLeft + boxW) : dispW - boxLeft)
            );
            return (
              <div
                style={{
                  left: boxLeft,
                  top: boxTop,
                  width: boxW,
                  height: boxH,
                }}
                className={`pointer-events-none absolute border-2 border-amber-400 bg-amber-400/10 ${
                  stackMenuOpen ? "z-40" : "z-20"
                }`}
              >
                <div
                  style={{ maxWidth: maxPillW }}
                  className={`pointer-events-auto absolute ${
                    placeAbove ? "-top-5" : "-bottom-5"
                  } ${
                    alignRight ? "right-0" : "left-0"
                  } inline-flex items-center gap-1 whitespace-nowrap bg-amber-400 text-[#0c0f15] font-semibold text-[10px] font-mono-code pl-1.5 pr-0.5 py-0.5 rounded shadow`}
                >
                  <span className="truncate">
                    {selectedNode.id || selectedNode.tag} ({selectedNode.rect.left},
                    {selectedNode.rect.top} · {selectedNode.rect.width}×
                    {selectedNode.rect.height})
                  </span>
                  {activeStack && (
                    <button
                      type="button"
                      onMouseDown={(e) => e.stopPropagation()}
                      onClick={(e) => {
                        e.stopPropagation();
                        setStackMenuOpen((v) => !v);
                      }}
                      title="Overlapping zones at this point (smallest first). Click to pick another zone, or click the same spot again to cycle."
                      className="inline-flex items-center gap-0.5 px-1 py-0.2 rounded bg-black/15 hover:bg-black/25 transition-colors cursor-pointer shrink-0"
                    >
                      <Layers className="w-2.5 h-2.5" />
                      <span>
                        {activeStackIdx + 1}/{activeStack.hits.length}
                      </span>
                      <ChevronDown className="w-2.5 h-2.5" />
                    </button>
                  )}
                  <button
                    type="button"
                    onMouseDown={(e) => e.stopPropagation()}
                    onClick={(e) => {
                      e.stopPropagation();
                      setStackMenuOpen(false);
                      onSelectObject(null);
                    }}
                    title="Clear selection (Esc)"
                    aria-label="Clear selection"
                    className="p-0.5 rounded hover:bg-black/15 transition-colors cursor-pointer shrink-0"
                  >
                    <X className="w-2.5 h-2.5" />
                  </button>
                </div>

                {/* Overlapping Zones Picker Dropdown */}
                {activeStack && stackMenuOpen && (
                  <div
                    onMouseDown={(e) => e.stopPropagation()}
                    onClick={(e) => e.stopPropagation()}
                    onMouseLeave={() => onHoverObject(null)}
                    className={`pointer-events-auto absolute ${
                      placeAbove ? "bottom-full mb-6" : "top-full mt-6"
                    } ${
                      alignRight ? "right-0" : "left-0"
                    } z-40 w-64 max-w-[calc(100vw-24px)] max-h-56 overflow-y-auto bg-[#141923] border border-[#2e394f] rounded-lg shadow-2xl py-1 text-[11px] font-sans`}
                  >
                    <div className="px-2.5 py-1 border-b border-[#222a3a] flex items-center justify-between text-[10px] uppercase tracking-wider text-slate-400">
                      <span>Overlapping zones ({activeStack.hits.length})</span>
                      <span className="normal-case tracking-normal text-slate-500">
                        smallest first
                      </span>
                    </div>
                    {activeStack.hits.map((cand) => {
                      const isCurrent = cand.obj_id === selectedNode.obj_id;
                      return (
                        <button
                          key={cand.obj_id}
                          type="button"
                          onMouseEnter={() =>
                            onHoverObject({ windowId: win.id, objId: cand.obj_id })
                          }
                          onClick={() => {
                            onSelectObject(client.inspectObject(win.id, cand.obj_id));
                            onHoverObject(null);
                            setStackMenuOpen(false);
                          }}
                          className={`w-full text-left px-2.5 py-1.5 flex items-center gap-1.5 transition-colors ${
                            isCurrent
                              ? "bg-amber-400/15 text-amber-200"
                              : "text-slate-200 hover:bg-[#1e2738]"
                          }`}
                        >
                          <span className="shrink-0 font-mono-code text-[9.5px] px-1 py-0 rounded bg-[#0c1018] border border-[#263044] text-teal-300">
                            {cand.tag}
                          </span>
                          <span className="truncate font-mono-code text-[11px] flex-1">
                            {formatCandidateLabel(cand)}
                          </span>
                          {cand.ghost && (
                            <span className="shrink-0 text-[9px] px-1 rounded bg-slate-700/60 text-slate-400">
                              ghost
                            </span>
                          )}
                          {cand.is_container && (
                            <span className="shrink-0 text-[9px] px-1 rounded bg-indigo-500/20 text-indigo-300">
                              group
                            </span>
                          )}
                          <span className="shrink-0 font-mono-code text-[10px] text-slate-500">
                            {cand.rect.width}×{cand.rect.height}
                          </span>
                        </button>
                      );
                    })}
                  </div>
                )}
              </div>
            );
          })()}
        </div>
      </div>
    );
  };

  return (
    <div
      className="h-full flex flex-col bg-[#0b0e14] select-none relative overflow-hidden"
      onClick={() => {
        if (ctxMenu) setCtxMenu(null);
        if (stackMenuOpen) setStackMenuOpen(false);
      }}
    >
      {/* Stage Top Control Bar */}
      <div className="min-h-9 px-2 py-1 border-b border-[#222938] bg-[#11151d] flex flex-nowrap sm:flex-wrap items-center gap-1.5 overflow-x-auto shrink-0">
        {/* Interact vs Pick Mode */}
        <div className="flex items-center bg-[#0b0e14] border border-[#222a3a] rounded-md p-0.5 gap-0.5">
          <button
            type="button"
            onClick={() => onPickModeChange(false)}
            title="Interact mode: click buttons, drag sliders, and test skin behavior (I)"
            className={`flex items-center gap-1 px-2 py-0.5 rounded text-[11.5px] font-medium transition-colors ${
              !pickMode
                ? "bg-[#1a3330] text-[#5ce0b8]"
                : "text-slate-400 hover:text-slate-200"
            }`}
          >
            <MousePointer className="w-3 h-3" />
            {!compact && <span>Interact</span>}
          </button>
          <button
            type="button"
            onClick={() => onPickModeChange(true)}
            title="Pick / Inspect mode: hover and click any widget to inspect bounds, XML, or sprite zone (V)"
            className={`flex items-center gap-1 px-2 py-0.5 rounded text-[11.5px] font-medium transition-colors ${
              pickMode
                ? "bg-amber-500/20 text-amber-300"
                : "text-slate-400 hover:text-slate-200"
            }`}
          >
            <Crosshair className="w-3 h-3" />
            {!compact && <span>Pick</span>}
          </button>
        </div>

        {/* Bounds overlay toggle */}
        <button
          type="button"
          onClick={() => onShowBoundsChange(!showBounds)}
          title="Overlay widget bounding boxes on the live skin"
          className={`flex items-center gap-1 px-1.5 py-0.5 rounded-md text-[11.5px] border transition-colors ${
            showBounds
              ? "bg-sky-500/15 text-sky-300 border-sky-500/35"
              : "bg-[#151a24] text-slate-400 border-[#242c3c] hover:text-slate-200"
          }`}
        >
          <Box className="w-3 h-3" />
          {!compact && <span>Bounds</span>}
        </button>

        {/* Clear active selection */}
        {selectedObj && (
          <button
            type="button"
            onClick={() => {
              setStackMenuOpen(false);
              onSelectObject(null);
            }}
            title="Clear selected element (Esc or click empty backdrop)"
            className="flex items-center gap-1 px-1.5 py-0.5 rounded-md text-[11.5px] border bg-amber-500/15 text-amber-300 border-amber-500/35 hover:bg-amber-500/25 transition-colors shrink-0"
          >
            <X className="w-3 h-3" />
            <span>Clear</span>
          </button>
        )}

        {/* Density 1x / 2x (Modern skins; 2x is walkit-only) */}
        {!summary.is_classic && (
          <div className="flex items-center bg-[#0b0e14] border border-[#222a3a] rounded-md p-0.5 text-[11px] font-mono-code">
            <button
              type="button"
              onClick={() => onDensityChange(1)}
              title="Render skin at 1x standard density (used by Winamp 5 and 1x displays)"
              className={`px-1.5 py-0.5 rounded ${
                densityScale === 1
                  ? "bg-[#1b2938] text-sky-300"
                  : "text-slate-500 hover:text-slate-300"
              }`}
            >
              1x
            </button>
            <button
              type="button"
              onClick={() => onDensityChange(2)}
              title="Walkit-only feature: render skin at 2x HiDPI density using @2x assets where available (Winamp 5 ignores @2x and uses 1x)"
              className={`px-1.5 py-0.5 rounded flex items-center gap-1 ${
                densityScale === 2
                  ? "bg-[#1a3330] text-[#5ce0b8]"
                  : "text-slate-500 hover:text-slate-300"
              }`}
            >
              <span>2x</span>
              {!compact && (
                <span className="hidden sm:inline text-[9px] font-sans uppercase tracking-wide opacity-75">
                  walkit
                </span>
              )}
            </button>
          </div>
        )}

        <div className="w-px h-4 bg-[#222938]" />

        {/* Window Visibility Pills */}
        <div className="flex items-center gap-1 flex-wrap">
          {summary.containers.map((c) => {
            const active = c.is_main ? !hideMain : c.visible;
            return (
              <button
                key={c.id}
                type="button"
                onClick={() => (c.is_main ? onToggleHideMain() : onToggleContainer(c))}
                title={
                  c.is_main
                    ? active
                      ? "Hide Main window on stage"
                      : "Show Main window on stage"
                    : active
                      ? `Hide ${c.name || c.id} window`
                      : `Show ${c.name || c.id} window`
                }
                className={`px-2 py-0.5 rounded text-[11px] font-medium border transition-colors ${
                  active
                    ? "bg-[#183833] text-[#6bf0c6] border-[#2d695e]"
                    : "bg-[#141923] text-slate-500 border-[#222a3a] hover:text-slate-300"
                }`}
              >
                {summary.is_classic ? classicFriendlyName(c.id) : c.name || c.id}
              </button>
            );
          })}
          {anyShadeable && (
            <button
              type="button"
              onClick={onToggleShadeAll}
              title="Toggle Shade (compact titlebar) mode across shadeable windows"
              className={`flex items-center gap-1 px-2 py-0.5 rounded text-[11px] border transition-colors ${
                allShaded
                  ? "bg-amber-500/20 text-amber-300 border-amber-500/35"
                  : "bg-[#141923] text-slate-400 border-[#222a3a] hover:text-slate-200"
              }`}
            >
              {allShaded ? <Maximize2 className="w-3 h-3" /> : <Minimize2 className="w-3 h-3" />}
              <span>Shade</span>
            </button>
          )}
        </div>

        {/* Right Zoom + Backdrop Controls */}
        <div className="ml-auto flex items-center gap-1 shrink-0">
          {!compact && (
            <select
              value={backdrop}
              onChange={(e) => setBackdrop(e.target.value as StageBackdrop)}
              title="Stage backdrop"
              aria-label="Stage backdrop"
              className="hidden sm:block bg-[#0b0e14] border border-[#222a3a] rounded-md px-1.5 py-0.5 text-[11px] text-slate-300 outline-none cursor-pointer"
            >
              <option value="dots">Bg: Dots</option>
              <option value="checker">Bg: Checker</option>
              <option value="black">Bg: Black</option>
              <option value="light">Bg: Light</option>
              <option value="desktop">Bg: Desktop</option>
            </select>
          )}

          <div className="flex items-center bg-[#0b0e14] border border-[#222a3a] rounded-md px-1 py-0.5 gap-0.5">
            <button
              type="button"
              onClick={() => setZoom((z) => Math.max(0.5, Number((z / 1.25).toFixed(2))))}
              title="Zoom out"
              aria-label="Zoom out"
              className="p-0.5 text-slate-400 hover:text-slate-100"
            >
              <ZoomOut className="w-3.5 h-3.5" />
            </button>
            <button
              type="button"
              onClick={resetView}
              title="Reset zoom and center stage"
              className="px-1 text-[11px] font-mono-code text-slate-300 hover:text-[#4ae3b5] min-w-[40px] text-center"
            >
              {Math.round(zoom * 100)}%
            </button>
            <button
              type="button"
              onClick={() => setZoom((z) => Math.min(16, Number((z * 1.25).toFixed(2))))}
              title={`Zoom in (or pinch / ${MOD_KEY}+scroll)`}
              aria-label="Zoom in"
              className="p-0.5 text-slate-400 hover:text-slate-100"
            >
              <ZoomIn className="w-3.5 h-3.5" />
            </button>
          </div>
        </div>
      </div>

      {/* Infinite Canvas Viewport */}
      <div
        ref={setViewportRef}
        onMouseDown={(e) => {
          // Middle-click on empty backdrop OR Space+left-drag pans smoothly
          if (spacePanning || (e.button === 1 && e.target === viewportEl)) {
            e.preventDefault();
            draggingPanRef.current = {
              startX: e.clientX,
              startY: e.clientY,
              origX: pan.x,
              origY: pan.y,
            };
            return;
          }
          // Left-clicking empty stage backdrop outside any skin window clears selection
          if (
            e.button === 0 &&
            selectedObj &&
            !(e.target as HTMLElement | null)?.closest("[data-stage-card]")
          ) {
            setStackMenuOpen(false);
            setCtxMenu(null);
            onSelectObject(null);
          }
        }}
        onMouseMove={(e) => {
          if (draggingPanRef.current) {
            setPan({
              x: draggingPanRef.current.origX + (e.clientX - draggingPanRef.current.startX),
              y: draggingPanRef.current.origY + (e.clientY - draggingPanRef.current.startY),
            });
          }
        }}
        onMouseUp={() => {
          draggingPanRef.current = null;
          activePointerWinRef.current = null;
        }}
        onAuxClick={(e) => {
          if (e.button === 1) e.preventDefault();
        }}
        className={`flex-1 relative ${compact ? "overflow-auto" : "overflow-hidden touch-none"} ${BACKDROP_CLASS[backdrop]} ${
          spacePanning ? "cursor-grab active:cursor-grabbing" : ""
        }`}
      >
        <div
          style={{
            transform: `translate(${pan.x}px, ${pan.y}px)`,
          }}
          className="min-w-full min-h-full flex flex-col items-center p-5 pb-12 gap-3.5"
        >
          <div className="my-auto flex flex-col items-center gap-3.5">
          {stageWindows.length === 0 && toastWindows.length === 0 ? (
            <div className="bg-[#131822]/90 border border-[#263044] rounded-xl px-5 py-4 text-center space-y-2 max-w-sm">
              <EyeOff className="w-5 h-5 text-slate-500 mx-auto" />
              <div className="text-[13px] font-medium text-slate-300">All windows are hidden</div>
              <p className="text-[11.5px] text-slate-500">
                Toggle any window pill above (like Main, EQ, or Playlist) to show it on the stage.
              </p>
            </div>
          ) : (
            stageWindows.map((win) => renderWindowCard(win, zoom, false))
          )}
          </div>
        </div>

        {/* Floating Bottom-Right Toast Overlay (e.g. Winamp Modern notifier) */}
        {toastWindows.length > 0 && (
          <div className="pointer-events-none absolute bottom-3 right-3 z-30 flex flex-col items-end gap-2 max-w-[90%]">
            {toastWindows.map((win) =>
              renderWindowCard(win, compact ? 1 : Math.min(zoom, 1.5), true)
            )}
          </div>
        )}

        {/* Subtle Floating Hint Pill in full Stage Mode */}
        {!compact && (
          <div className="pointer-events-none hidden md:flex absolute bottom-3 left-3 items-center gap-2 bg-[#10141d]/85 border border-[#232b3c] rounded-lg px-2.5 py-1 text-[11px] text-slate-400 backdrop-blur-sm">
            <Hand className="w-3 h-3 text-slate-500" />
            <span>Space+Drag to pan</span>
            <span className="text-slate-600">·</span>
            <span>Pinch / {MOD_KEY}+Scroll to zoom</span>
            <span className="text-slate-600">·</span>
            <span>Right/Middle-click any widget for actions</span>
          </div>
        )}
      </div>

      {/* Right-click & Middle-click Widget Context Menu */}
      {ctxMenu && (
        <div
          style={{
            left: Math.max(8, Math.min(ctxMenu.x, window.innerWidth - 268)),
            top: Math.max(
              8,
              Math.min(ctxMenu.y, window.innerHeight - (ctxMenu.hits.length > 1 ? 380 : 220))
            ),
          }}
          className="fixed z-50 w-64 bg-[#141923] border border-[#2e394f] rounded-xl shadow-2xl py-1.5 text-[12px]"
          onClick={(e) => e.stopPropagation()}
          onMouseLeave={() => onHoverObject(null)}
        >
          <div className="px-3 py-1 border-b border-[#222a3a] mb-1">
            <div className="font-mono-code text-[11.5px] font-semibold text-[#5ce0b8] truncate">
              {ctxMenu.inspection.classic_zone_label ||
                ctxMenu.inspection.node.id ||
                ctxMenu.inspection.node.tag}
            </div>
            <div className="text-[10.5px] text-slate-500">
              {ctxMenu.inspection.node.class_name} · {ctxMenu.inspection.node.rect.width}×
              {ctxMenu.inspection.node.rect.height}
            </div>
          </div>

          {(ctxMenu.inspection.classic_sheet || ctxMenu.inspection.bitmaps.length > 0) && (
            <button
              type="button"
              onClick={() => {
                const targetFile =
                  ctxMenu.inspection.classic_sheet || ctxMenu.inspection.bitmaps[0].file;
                const zoneId =
                  ctxMenu.inspection.classic_zone_id || ctxMenu.inspection.bitmaps[0]?.id;
                onPaintAsset(targetFile, zoneId);
                setCtxMenu(null);
              }}
              className="w-full text-left px-3 py-1.5 text-slate-200 hover:bg-[#1e2738] flex items-center gap-2"
            >
              <Paintbrush className="w-3.5 h-3.5 text-[#4ae3b5]" />
              <span>Paint Sprite / Zone</span>
            </button>
          )}

          {ctxMenu.inspection.xml_file && (
            <button
              type="button"
              onClick={() => {
                onJumpToCode(
                  ctxMenu.inspection.xml_file!,
                  ctxMenu.inspection.xml_line ?? undefined
                );
                setCtxMenu(null);
              }}
              className="w-full text-left px-3 py-1.5 text-slate-200 hover:bg-[#1e2738] flex items-center gap-2"
            >
              <Code2 className="w-3.5 h-3.5 text-amber-300" />
              <span className="truncate">
                Jump to {ctxMenu.inspection.xml_file}:{ctxMenu.inspection.xml_line}
              </span>
            </button>
          )}

          {(ctxMenu.inspection.classic_sheet || ctxMenu.inspection.modern_doc_tag) && (
            <button
              type="button"
              onClick={() => {
                if (ctxMenu.inspection.classic_sheet) {
                  onOpenDocsTarget(
                    "classic",
                    ctxMenu.inspection.classic_sheet,
                    ctxMenu.inspection.classic_zone_id ?? undefined
                  );
                } else if (ctxMenu.inspection.modern_doc_tag) {
                  onOpenDocsTarget("xml", ctxMenu.inspection.modern_doc_tag);
                }
                setCtxMenu(null);
              }}
              className="w-full text-left px-3 py-1.5 text-slate-200 hover:bg-[#1e2738] flex items-center gap-2"
            >
              <BookOpen className="w-3.5 h-3.5 text-sky-400" />
              <span>View Element Docs</span>
            </button>
          )}

          <button
            type="button"
            onClick={async () => {
              const id =
                ctxMenu.inspection.classic_zone_id ||
                ctxMenu.inspection.node.id ||
                ctxMenu.inspection.node.tag;
              await copyToClipboard(id);
              onNotify(`Copied "${id}"`);
              setCtxMenu(null);
            }}
            className="w-full text-left px-3 py-1.5 text-slate-300 hover:bg-[#1e2738] flex items-center gap-2"
          >
            <Copy className="w-3.5 h-3.5 text-slate-400" />
            <span>Copy Element / Zone ID</span>
          </button>

          <button
            type="button"
            onClick={() => {
              onSelectObject(null);
              setCtxMenu(null);
            }}
            className="w-full text-left px-3 py-1.5 text-slate-400 hover:text-amber-300 hover:bg-[#1e2738] flex items-center gap-2"
          >
            <X className="w-3.5 h-3.5" />
            <span>Clear Selection</span>
          </button>

          {ctxMenu.hits.length > 1 && (
            <div className="mt-1 pt-1 border-t border-[#222a3a]">
              <div className="px-3 py-1 flex items-center justify-between text-[10px] uppercase tracking-wider text-slate-400">
                <span className="flex items-center gap-1">
                  <Layers className="w-3 h-3 text-amber-300" />
                  <span>Overlapping ({ctxMenu.hits.length})</span>
                </span>
                <span className="normal-case tracking-normal text-slate-500">smallest first</span>
              </div>
              <div className="max-h-40 overflow-y-auto">
                {ctxMenu.hits.map((cand) => {
                  const isCurrent = cand.obj_id === ctxMenu.inspection.node.obj_id;
                  return (
                    <button
                      key={cand.obj_id}
                      type="button"
                      onMouseEnter={() =>
                        onHoverObject({ windowId: ctxMenu.windowId, objId: cand.obj_id })
                      }
                      onClick={() => {
                        const next = client.inspectObject(ctxMenu.windowId, cand.obj_id);
                        if (next) {
                          onSelectObject(next);
                          setCtxMenu((prev) => (prev ? { ...prev, inspection: next } : null));
                        }
                      }}
                      className={`w-full text-left px-3 py-1 flex items-center gap-1.5 text-[11px] transition-colors ${
                        isCurrent
                          ? "bg-amber-400/15 text-amber-200"
                          : "text-slate-300 hover:bg-[#1e2738]"
                      }`}
                    >
                      <span className="shrink-0 font-mono-code text-[9.5px] px-1 rounded bg-[#0c1018] border border-[#263044] text-teal-300">
                        {cand.tag}
                      </span>
                      <span className="truncate font-mono-code flex-1">
                        {formatCandidateLabel(cand)}
                      </span>
                      {cand.ghost && (
                        <span className="shrink-0 text-[9px] px-1 rounded bg-slate-700/60 text-slate-400">
                          ghost
                        </span>
                      )}
                      {cand.is_container && (
                        <span className="shrink-0 text-[9px] px-1 rounded bg-indigo-500/20 text-indigo-300">
                          group
                        </span>
                      )}
                      <span className="shrink-0 font-mono-code text-[10px] text-slate-500">
                        {cand.rect.width}×{cand.rect.height}
                      </span>
                    </button>
                  );
                })}
              </div>
            </div>
          )}
        </div>
      )}
    </div>
  );
};
