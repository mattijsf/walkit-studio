// SPDX-License-Identifier: GPL-3.0-or-later

import React, { useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import {
  AlertTriangle,
  BookOpen,
  Circle,
  Copy,
  Eraser,
  FlipHorizontal2,
  FlipVertical2,
  Grid,
  Grid3x3,
  Layers,
  Lock,
  Minus,
  MousePointer2,
  PaintBucket,
  Pencil,
  Pipette,
  Redo2,
  Scissors,
  Sparkles,
  Square,
  SquareCheck,
  Trash2,
  Undo2,
  Unlock,
  ZoomIn,
  ZoomOut,
} from "lucide-react";
import type { StudioClient } from "../lib/engine";
import { ALT_KEY, MOD_KEY, loadUiPrefs, patchUiPrefs } from "../lib/session";
import { copyToClipboard } from "../lib/session";
import { useViewportGestures } from "../lib/useViewportGestures";
import type { ImageInfo, ProjectSummary, SpriteZone } from "../types/studio";

type PaintTool =
  | "select"
  | "pencil"
  | "eraser"
  | "fill"
  | "line"
  | "rect"
  | "fillrect"
  | "ellipse"
  | "eyedropper";

type ZoneOverlayMode = "all" | "active" | "none";

interface PixelStudioProps {
  client: StudioClient;
  summary: ProjectSummary;
  activePath: string;
  projectRev?: number;
  preferProjectUndo?: boolean;
  initialZoneId?: string | null;
  initialLockZone?: boolean;
  onActiveZoneChange?: (zoneId: string | null) => void;
  onSelectImagePath: (path: string) => void;
  onSummaryChange: (summary: ProjectSummary) => void;
  onLivePixelMutated: () => void;
  onProjectUndo?: () => boolean;
  onProjectRedo?: () => boolean;
  onOpenDocsTarget: (kind: "xml" | "classic" | "maki", target: string, zoneId?: string) => void;
  onNotify: (msg: string) => void;
}

const CLASSIC_SWATCHES = [
  "#000000",
  "#181B24",
  "#2B3242",
  "#475569",
  "#94A3B8",
  "#E2E8F0",
  "#FFFFFF",
  "#FF00FF", // Classic transparent key color!
  "#00FF00",
  "#4AE3B5",
  "#00D2FF",
  "#3B82F6",
  "#8B5CF6",
  "#FBBF24",
  "#F97316",
  "#EF4444",
];

function hexToRgba(hex: string, alpha = 255): [number, number, number, number] {
  const clean = hex.replace(/^#/, "");
  const r = parseInt(clean.slice(0, 2), 16) || 0;
  const g = parseInt(clean.slice(2, 4), 16) || 0;
  const b = parseInt(clean.slice(4, 6), 16) || 0;
  return [r, g, b, alpha];
}

function rgbaToHex(r: number, g: number, b: number): string {
  return (
    "#" +
    [r, g, b]
      .map((v) => Math.max(0, Math.min(255, v | 0)).toString(16).padStart(2, "0"))
      .join("")
      .toUpperCase()
  );
}

function bresenhamLine(x0: number, y0: number, x1: number, y1: number): [number, number][] {
  const pts: [number, number][] = [];
  let dx = Math.abs(x1 - x0);
  let dy = Math.abs(y1 - y0);
  const sx = x0 < x1 ? 1 : -1;
  const sy = y0 < y1 ? 1 : -1;
  let err = dx - dy;
  let cx = x0;
  let cy = y0;
  while (true) {
    pts.push([cx, cy]);
    if (cx === x1 && cy === y1) break;
    const e2 = 2 * err;
    if (e2 > -dy) {
      err -= dy;
      cx += sx;
    }
    if (e2 < dx) {
      err += dx;
      cy += sy;
    }
  }
  return pts;
}

function ellipsePoints(x0: number, y0: number, x1: number, y1: number): [number, number][] {
  const pts: [number, number][] = [];
  const minX = Math.min(x0, x1);
  const maxX = Math.max(x0, x1);
  const minY = Math.min(y0, y1);
  const maxY = Math.max(y0, y1);
  const cx = (minX + maxX) / 2;
  const cy = (minY + maxY) / 2;
  const rx = Math.max(0.5, (maxX - minX) / 2);
  const ry = Math.max(0.5, (maxY - minY) / 2);
  const steps = Math.max(24, Math.ceil(Math.PI * 2 * Math.max(rx, ry) * 2));
  const seen = new Set<string>();
  for (let i = 0; i <= steps; i++) {
    const a = (i / steps) * Math.PI * 2;
    const px = Math.round(cx + Math.cos(a) * rx);
    const py = Math.round(cy + Math.sin(a) * ry);
    const k = `${px},${py}`;
    if (!seen.has(k)) {
      seen.add(k);
      pts.push([px, py]);
    }
  }
  return pts;
}

export const PixelStudio: React.FC<PixelStudioProps> = ({
  client,
  summary,
  activePath,
  projectRev = 0,
  preferProjectUndo = false,
  initialZoneId,
  initialLockZone,
  onActiveZoneChange,
  onSelectImagePath,
  onSummaryChange,
  onLivePixelMutated,
  onProjectUndo,
  onProjectRedo,
  onOpenDocsTarget,
  onNotify,
}) => {
  const [info, setInfo] = useState<ImageInfo | null>(null);
  const [loadError, setLoadError] = useState<string | null>(null);
  const [reloadNonce, setReloadNonce] = useState(0);
  const [pixelLoadSeq, setPixelLoadSeq] = useState(0);
  const [tool, setTool] = useState<PaintTool>(
    () => (loadUiPrefs().paintTool as PaintTool) || "pencil"
  );
  const [brushSize, setBrushSize] = useState(() => loadUiPrefs().paintBrushSize ?? 1);
  const [colorHex, setColorHex] = useState(() => loadUiPrefs().paintColorHex || "#4AE3B5");
  const [colorAlpha, setColorAlpha] = useState(() => loadUiPrefs().paintColorAlpha ?? 255);
  const [classicMagentaErase, setClassicMagentaErase] = useState(false);
  const [recentColors, setRecentColors] = useState<string[]>(
    () => loadUiPrefs().paintRecentColors || ["#4AE3B5", "#FBBF24", "#FFFFFF", "#000000"]
  );
  const [zoom, setZoom] = useState(4);
  const [pan, setPan] = useState({ x: 0, y: 0 });
  const [showGrid, setShowGrid] = useState(() => loadUiPrefs().paintShowGrid ?? true);
  const [zoneOverlay, setZoneOverlay] = useState<ZoneOverlayMode>(
    () => (loadUiPrefs().paintZoneOverlay as ZoneOverlayMode) || "all"
  );
  const [activeZoneId, setActiveZoneId] = useState<string | null>(initialZoneId ?? null);
  const [lockToZone, setLockToZone] = useState(
    () => initialLockZone ?? loadUiPrefs().paintLockToZone ?? false
  );
  const [symH, setSymH] = useState(() => loadUiPrefs().paintSymH ?? false);
  const [symV, setSymV] = useState(() => loadUiPrefs().paintSymV ?? false);

  useEffect(() => {
    patchUiPrefs({
      paintTool: tool,
      paintBrushSize: brushSize,
      paintColorHex: colorHex,
      paintColorAlpha: colorAlpha,
      paintRecentColors: recentColors,
      paintShowGrid: showGrid,
      paintZoneOverlay: zoneOverlay,
      paintLockToZone: lockToZone,
      paintSymH: symH,
      paintSymV: symV,
    });
  }, [
    tool,
    brushSize,
    colorHex,
    colorAlpha,
    recentColors,
    showGrid,
    zoneOverlay,
    lockToZone,
    symH,
    symV,
  ]);
  const [hoverPx, setHoverPx] = useState<{
    x: number;
    y: number;
    rgba: [number, number, number, number];
    genex?: { index: number; name: string } | null;
  } | null>(null);
  const [spacePanning, setSpacePanning] = useState(false);

  // Undo / Redo counters (actual snapshots live in refs for instant performance)
  const [undoCount, setUndoCount] = useState(0);
  const [redoCount, setRedoCount] = useState(0);

  // Region Maker & 9-Slice Popovers
  const [regionOpen, setRegionOpen] = useState(false);
  const [regionKeyHex, setRegionKeyHex] = useState("#FF00FF");
  const [regionTol, setRegionTol] = useState(18);
  const [regionPreview, setRegionPreview] = useState<{
    section: string;
    rect_count: number;
    body: string;
  } | null>(null);

  const [slice9Open, setSlice9Open] = useState(false);
  const [slice9Prefix, setSlice9Prefix] = useState("panel.bg");
  const [slice9Border, setSlice9Border] = useState(8);
  const [slice9Xml, setSlice9Xml] = useState<string | null>(null);

  const pixelsRef = useRef<Uint8ClampedArray | null>(null);
  const dimsRef = useRef<{ w: number; h: number }>({ w: 0, h: 0 });
  const undoStackRef = useRef<Uint8ClampedArray[]>([]);
  const redoStackRef = useRef<Uint8ClampedArray[]>([]);
  const canvasRef = useRef<HTMLCanvasElement>(null);
  const { setViewportRef } = useViewportGestures({
    minZoom: 1,
    maxZoom: 48,
    zoom,
    setZoom,
    pan,
    setPan,
    allowWheelPan: true,
  });

  const drawingRef = useRef<{
    active: boolean;
    lastX: number;
    lastY: number;
    startX: number;
    startY: number;
    snapshot: Uint8ClampedArray | null;
    previewPts: [number, number][] | null;
  }>({
    active: false,
    lastX: 0,
    lastY: 0,
    startX: 0,
    startY: 0,
    snapshot: null,
    previewPts: null,
  });

  const panDragRef = useRef<{ startX: number; startY: number; origX: number; origY: number } | null>(
    null
  );
  const onSelectImagePathRef = useRef(onSelectImagePath);
  onSelectImagePathRef.current = onSelectImagePath;

  // Active zone scaled to current image coordinates (1x or 2x)
  const activeZone: SpriteZone | null = useMemo(() => {
    if (!info || !activeZoneId) return null;
    return info.zones.find((z) => z.id.toLowerCase() === activeZoneId.toLowerCase()) ?? null;
  }, [info, activeZoneId]);

  const zoneMult = info?.is_hi_dpi ? 2 : 1;

  // Blit `pixelsRef` onto the display canvas
  const redrawCanvas = useCallback((previewPts?: [number, number][] | null, previewColor?: [number, number, number, number]) => {
    const canvas = canvasRef.current;
    const px = pixelsRef.current;
    const { w, h } = dimsRef.current;
    if (!canvas || !px || w === 0 || h === 0) return;
    if (canvas.width !== w || canvas.height !== h) {
      canvas.width = w;
      canvas.height = h;
    }
    const ctx = canvas.getContext("2d");
    if (!ctx) return;
    const buf = new Uint8ClampedArray(px);
    if (previewPts && previewColor) {
      for (const [x, y] of previewPts) {
        if (x < 0 || y < 0 || x >= w || y >= h) continue;
        const idx = (y * w + x) * 4;
        buf[idx] = previewColor[0];
        buf[idx + 1] = previewColor[1];
        buf[idx + 2] = previewColor[2];
        buf[idx + 3] = previewColor[3];
      }
    }
    ctx.putImageData(new ImageData(buf, w, h), 0, 0);
  }, []);

  // Load image whenever `activePath` or `reloadNonce` changes
  useEffect(() => {
    if (!activePath) {
      setInfo(null);
      setLoadError(null);
      return;
    }
    const tryLoad = (targetPath: string) => {
      const imgInfo = client.decodeImageInfo(targetPath);
      const decoded = client.decodeImagePixels(imgInfo.path);
      pixelsRef.current = decoded.rgba;
      dimsRef.current = { w: decoded.width, h: decoded.height };
      undoStackRef.current = [];
      redoStackRef.current = [];
      setUndoCount(0);
      setRedoCount(0);
      setInfo(imgInfo);
      setLoadError(null);
      setPan({ x: 0, y: 0 });
      const isNarrow = typeof window !== "undefined" && window.innerWidth < 768;
      const idealZoom = isNarrow
        ? Math.max(1, Math.min(4, Math.floor((window.innerWidth - 76) / Math.max(1, decoded.width))))
        : decoded.width <= 96
          ? 6
          : decoded.width <= 200
            ? 4
            : decoded.width <= 360
              ? 3
              : 2;
      setZoom(idealZoom);
      setRegionPreview(null);
      setSlice9Xml(null);
      setPixelLoadSeq((n) => n + 1);
    };

    try {
      tryLoad(activePath);
    } catch (e) {
      // If a @2x companion was removed or missing, fall back cleanly to its 1x base image
      const fallback1x = activePath.replace(/@2x(\.[^./]+)$/i, "$1");
      if (fallback1x !== activePath) {
        try {
          tryLoad(fallback1x);
          onSelectImagePathRef.current(fallback1x);
          return;
        } catch {
          // Fall through to error display below
        }
      }
      setInfo(null);
      setLoadError(String(e));
    }
  }, [client, activePath, reloadNonce, projectRev, redrawCanvas]);

  // Blit decoded pixels synchronously once `<canvas>` mounts or image data reloads
  useLayoutEffect(() => {
    if (!info) return;
    redrawCanvas();
  }, [info, pixelLoadSeq, redrawCanvas]);

  // Sync zone selection & optional Lock Zone whenever the sidebar/inspector picks a zone
  useEffect(() => {
    if (!info) return;
    if (
      initialZoneId &&
      info.zones.some((z) => z.id.toLowerCase() === initialZoneId.toLowerCase())
    ) {
      setActiveZoneId(initialZoneId);
      if (initialLockZone !== undefined) {
        setLockToZone(initialLockZone);
      }
    } else if (!initialZoneId) {
      setActiveZoneId(null);
      setLockToZone(false);
    }
  }, [info, initialZoneId, initialLockZone]);

  // Clamp bounds when Lock to Zone is active
  const activeClampRect = useCallback(() => {
    const { w, h } = dimsRef.current;
    if (lockToZone && activeZone) {
      return {
        minX: Math.max(0, activeZone.x * zoneMult),
        minY: Math.max(0, activeZone.y * zoneMult),
        maxX: Math.min(w - 1, (activeZone.x + activeZone.w) * zoneMult - 1),
        maxY: Math.min(h - 1, (activeZone.y + activeZone.h) * zoneMult - 1),
      };
    }
    return { minX: 0, minY: 0, maxX: w - 1, maxY: h - 1 };
  }, [lockToZone, activeZone, zoneMult]);

  const pushUndoSnapshot = useCallback((snap: Uint8ClampedArray) => {
    undoStackRef.current.push(new Uint8ClampedArray(snap));
    if (undoStackRef.current.length > 50) undoStackRef.current.shift();
    redoStackRef.current = [];
    setUndoCount(undoStackRef.current.length);
    setRedoCount(0);
  }, []);

  const commitPixels = useCallback(
    (liveOnly: boolean) => {
      if (!info || !pixelsRef.current) return;
      const { w, h } = dimsRef.current;
      try {
        client.commitImageRgba(info.path, w, h, pixelsRef.current, liveOnly);
        onLivePixelMutated();
        if (!liveOnly) {
          onSummaryChange(client.summary());
        }
      } catch (e) {
        onNotify(`Save pixel error: ${String(e)}`);
      }
    },
    [client, info, onLivePixelMutated, onSummaryChange, onNotify]
  );

  const handleUndo = useCallback(() => {
    if (preferProjectUndo && summary.can_undo_project && onProjectUndo?.()) {
      return;
    }
    if (!pixelsRef.current || undoStackRef.current.length === 0) {
      if (summary.can_undo_project) onProjectUndo?.();
      return;
    }
    const prev = undoStackRef.current.pop()!;
    redoStackRef.current.push(new Uint8ClampedArray(pixelsRef.current));
    pixelsRef.current = prev;
    setUndoCount(undoStackRef.current.length);
    setRedoCount(redoStackRef.current.length);
    redrawCanvas();
    commitPixels(false);
  }, [preferProjectUndo, summary.can_undo_project, onProjectUndo, redrawCanvas, commitPixels]);

  const handleRedo = useCallback(() => {
    if (preferProjectUndo && summary.can_redo_project && onProjectRedo?.()) {
      return;
    }
    if (!pixelsRef.current || redoStackRef.current.length === 0) {
      if (summary.can_redo_project) onProjectRedo?.();
      return;
    }
    const next = redoStackRef.current.pop()!;
    undoStackRef.current.push(new Uint8ClampedArray(pixelsRef.current));
    pixelsRef.current = next;
    setUndoCount(undoStackRef.current.length);
    setRedoCount(redoStackRef.current.length);
    redrawCanvas();
    commitPixels(false);
  }, [preferProjectUndo, summary.can_redo_project, onProjectRedo, redrawCanvas, commitPixels]);

  // Keyboard shortcuts for tools & Undo/Redo
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if (
        e.target instanceof HTMLInputElement ||
        e.target instanceof HTMLTextAreaElement ||
        (e.target as HTMLElement)?.isContentEditable
      ) {
        return;
      }
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "z") {
        e.preventDefault();
        if (e.shiftKey) handleRedo();
        else handleUndo();
        return;
      }
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "y") {
        e.preventDefault();
        handleRedo();
        return;
      }
      if (e.code === "Space" && !e.repeat) {
        setSpacePanning(true);
        return;
      }
      if (e.metaKey || e.ctrlKey || e.altKey) return;
      const k = e.key.toLowerCase();
      if (k === "v") setTool("select");
      else if (k === "b") setTool("pencil");
      else if (k === "e") setTool("eraser");
      else if (k === "g") setTool("fill");
      else if (k === "l") setTool("line");
      else if (k === "r") setTool("rect");
      else if (k === "o") setTool("ellipse");
      else if (k === "i") setTool("eyedropper");
      else if (k === "[") setBrushSize((s) => Math.max(1, s - 1));
      else if (k === "]") setBrushSize((s) => Math.min(16, s + 1));
    };
    const onKeyUp = (e: KeyboardEvent) => {
      if (e.code === "Space") setSpacePanning(false);
    };
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("keyup", onKeyUp);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("keyup", onKeyUp);
    };
  }, [handleUndo, handleRedo]);

  const currentRgba = useCallback((): [number, number, number, number] => {
    if (tool === "eraser") {
      if (classicMagentaErase || summary.is_classic) {
        return [255, 0, 255, 255];
      }
      return [0, 0, 0, 0];
    }
    return hexToRgba(colorHex, colorAlpha);
  }, [tool, classicMagentaErase, summary.is_classic, colorHex, colorAlpha]);

  const stampPixel = useCallback(
    (px: Uint8ClampedArray, cx: number, cy: number, col: [number, number, number, number]) => {
      const { w } = dimsRef.current;
      const bounds = activeClampRect();
      const half = Math.floor(brushSize / 2);

      const putOne = (x: number, y: number) => {
        if (x < bounds.minX || x > bounds.maxX || y < bounds.minY || y > bounds.maxY) return;
        const idx = (y * w + x) * 4;
        px[idx] = col[0];
        px[idx + 1] = col[1];
        px[idx + 2] = col[2];
        px[idx + 3] = col[3];
      };

      const plotBrush = (bx: number, by: number) => {
        for (let dy = 0; dy < brushSize; dy++) {
          for (let dx = 0; dx < brushSize; dx++) {
            putOne(bx - half + dx, by - half + dy);
          }
        }
      };

      plotBrush(cx, cy);
      if (symH) {
        const mx = bounds.minX + bounds.maxX - cx;
        plotBrush(mx, cy);
      }
      if (symV) {
        const my = bounds.minY + bounds.maxY - cy;
        plotBrush(cx, my);
      }
      if (symH && symV) {
        const mx = bounds.minX + bounds.maxX - cx;
        const my = bounds.minY + bounds.maxY - cy;
        plotBrush(mx, my);
      }
    },
    [activeClampRect, brushSize, symH, symV]
  );

  const floodFill = useCallback(
    (startX: number, startY: number, col: [number, number, number, number]) => {
      const px = pixelsRef.current;
      if (!px) return;
      const { w } = dimsRef.current;
      const b = activeClampRect();
      if (startX < b.minX || startX > b.maxX || startY < b.minY || startY > b.maxY) return;

      const sIdx = (startY * w + startX) * 4;
      const tr = px[sIdx];
      const tg = px[sIdx + 1];
      const tb = px[sIdx + 2];
      const ta = px[sIdx + 3];
      if (tr === col[0] && tg === col[1] && tb === col[2] && ta === col[3]) return;

      pushUndoSnapshot(px);
      const stack: [number, number][] = [[startX, startY]];
      const visited = new Uint8Array((b.maxX - b.minX + 1) * (b.maxY - b.minY + 1));
      const bw = b.maxX - b.minX + 1;

      while (stack.length > 0) {
        const [x, y] = stack.pop()!;
        if (x < b.minX || x > b.maxX || y < b.minY || y > b.maxY) continue;
        const vIdx = (y - b.minY) * bw + (x - b.minX);
        if (visited[vIdx]) continue;
        const idx = (y * w + x) * 4;
        if (px[idx] !== tr || px[idx + 1] !== tg || px[idx + 2] !== tb || px[idx + 3] !== ta) {
          continue;
        }
        visited[vIdx] = 1;
        px[idx] = col[0];
        px[idx + 1] = col[1];
        px[idx + 2] = col[2];
        px[idx + 3] = col[3];
        stack.push([x + 1, y], [x - 1, y], [x, y + 1], [x, y - 1]);
      }
      redrawCanvas();
      commitPixels(false);
    },
    [activeClampRect, pushUndoSnapshot, redrawCanvas, commitPixels]
  );

  const sampleColor = useCallback(
    (x: number, y: number) => {
      const px = pixelsRef.current;
      const { w, h } = dimsRef.current;
      if (!px || x < 0 || y < 0 || x >= w || y >= h) return;
      const idx = (y * w + x) * 4;
      const hex = rgbaToHex(px[idx], px[idx + 1], px[idx + 2]);
      setColorHex(hex);
      setColorAlpha(px[idx + 3]);
      setRecentColors((prev) => [hex, ...prev.filter((c) => c !== hex)].slice(0, 12));
      onNotify(`Picked ${hex} (alpha ${px[idx + 3]})`);
    },
    [onNotify]
  );

  const flipActiveRegion = (axis: "h" | "v") => {
    const px = pixelsRef.current;
    if (!px) return;
    const { w } = dimsRef.current;
    const b = activeClampRect();
    pushUndoSnapshot(px);
    const copy = new Uint8ClampedArray(px);
    for (let y = b.minY; y <= b.maxY; y++) {
      for (let x = b.minX; x <= b.maxX; x++) {
        const sx = axis === "h" ? b.minX + b.maxX - x : x;
        const sy = axis === "v" ? b.minY + b.maxY - y : y;
        const dst = (y * w + x) * 4;
        const src = (sy * w + sx) * 4;
        px[dst] = copy[src];
        px[dst + 1] = copy[src + 1];
        px[dst + 2] = copy[src + 2];
        px[dst + 3] = copy[src + 3];
      }
    }
    redrawCanvas();
    commitPixels(false);
  };

  const clearActiveRegion = () => {
    const px = pixelsRef.current;
    if (!px) return;
    const { w } = dimsRef.current;
    const b = activeClampRect();
    pushUndoSnapshot(px);
    const fill: [number, number, number, number] = summary.is_classic
      ? [255, 0, 255, 255]
      : [0, 0, 0, 0];
    for (let y = b.minY; y <= b.maxY; y++) {
      for (let x = b.minX; x <= b.maxX; x++) {
        const dst = (y * w + x) * 4;
        px[dst] = fill[0];
        px[dst + 1] = fill[1];
        px[dst + 2] = fill[2];
        px[dst + 3] = fill[3];
      }
    }
    redrawCanvas();
    commitPixels(false);
  };

  const getPixelCoords = (e: React.MouseEvent<HTMLCanvasElement>) => {
    const rect = e.currentTarget.getBoundingClientRect();
    const { w, h } = dimsRef.current;
    const x = Math.floor(((e.clientX - rect.left) / rect.width) * w);
    const y = Math.floor(((e.clientY - rect.top) / rect.height) * h);
    return {
      x: Math.max(0, Math.min(w - 1, x)),
      y: Math.max(0, Math.min(h - 1, y)),
    };
  };

  const buildShapePoints = (
    t: PaintTool,
    x0: number,
    y0: number,
    x1: number,
    y1: number
  ): [number, number][] => {
    if (t === "line") return bresenhamLine(x0, y0, x1, y1);
    if (t === "ellipse") return ellipsePoints(x0, y0, x1, y1);
    const minX = Math.min(x0, x1);
    const maxX = Math.max(x0, x1);
    const minY = Math.min(y0, y1);
    const maxY = Math.max(y0, y1);
    const pts: [number, number][] = [];
    if (t === "fillrect") {
      for (let y = minY; y <= maxY; y++) {
        for (let x = minX; x <= maxX; x++) pts.push([x, y]);
      }
      return pts;
    }
    if (t === "rect") {
      for (let x = minX; x <= maxX; x++) {
        pts.push([x, minY], [x, maxY]);
      }
      for (let y = minY + 1; y < maxY; y++) {
        pts.push([minX, y], [maxX, y]);
      }
      return pts;
    }
    return pts;
  };

  // All available image files in project for quick switcher
  const imageFiles = useMemo(
    () => summary.files.filter((f) => f.kind === "image" && !f.is_hi_dpi),
    [summary.files]
  );

  // Check if there is a 1x/2x divergence warning for this file
  const divergenceWarn = useMemo(() => {
    if (!info) return null;
    return (
      summary.validation.find(
        (v) =>
          v.severity === "warn" &&
          v.file.toLowerCase() === info.base_1x_path.toLowerCase() &&
          v.message.toLowerCase().includes("2x")
      ) ?? null
    );
  }, [summary.validation, info]);

  if (!activePath || !info) {
    return (
      <div className="h-full flex items-center justify-center bg-[#0b0e14] p-6">
        <div className="max-w-md text-center space-y-3 bg-[#121721] border border-[#222a3a] rounded-xl p-6">
          <Layers className="w-8 h-8 text-[#4ae3b5] mx-auto" />
          <div className="text-[14px] font-semibold text-slate-100">
            {loadError ? "Could not open image" : "Pick a sprite sheet to paint"}
          </div>
          {loadError ? (
            <p className="text-[12px] text-rose-300 font-mono-code">{loadError}</p>
          ) : (
            <p className="text-[12px] text-slate-400">
              Select any bitmap or PNG from the Files sidebar or pick one below.
            </p>
          )}
          {imageFiles.length > 0 && (
            <div className="flex flex-wrap justify-center gap-1.5 pt-2">
              {imageFiles.slice(0, 8).map((f) => (
                <button
                  key={f.path}
                  type="button"
                  onClick={() => onSelectImagePath(f.path)}
                  className="px-2.5 py-1 rounded-md bg-[#182130] hover:bg-[#1f2c40] border border-[#2c384e] text-[11.5px] font-mono-code text-sky-300"
                >
                  {f.path}
                </button>
              ))}
            </div>
          )}
        </div>
      </div>
    );
  }

  const dispW = Math.round(info.width * zoom);
  const dispH = Math.round(info.height * zoom);

  const TOOLS: {
    id: PaintTool;
    label: string;
    key: string;
    icon: React.ComponentType<{ className?: string }>;
  }[] = [
    { id: "select", label: "Zone Select", key: "V", icon: MousePointer2 },
    { id: "pencil", label: "Pencil", key: "B", icon: Pencil },
    { id: "eraser", label: "Eraser", key: "E", icon: Eraser },
    { id: "fill", label: "Fill Bucket", key: "G", icon: PaintBucket },
    { id: "line", label: "Line", key: "L", icon: Minus },
    { id: "rect", label: "Rectangle", key: "R", icon: Square },
    { id: "fillrect", label: "Filled Rect", key: "", icon: SquareCheck },
    { id: "ellipse", label: "Ellipse", key: "O", icon: Circle },
    { id: "eyedropper", label: "Eyedropper", key: "I", icon: Pipette },
  ];

  return (
    <div className="h-full flex flex-col bg-[#0b0e14] select-none overflow-hidden">
      {/* Top Pixel Toolbar */}
      <div className="min-h-10 px-2.5 py-1.5 border-b border-[#222938] bg-[#11151d] flex flex-nowrap sm:flex-wrap items-center gap-2 overflow-x-auto shrink-0">
        {/* Sheet selector + dimensions */}
        <select
          value={info.base_1x_path}
          onChange={(e) => onSelectImagePath(e.target.value)}
          className="bg-[#0b0e14] border border-[#263044] rounded-md px-2 py-1 text-[12px] font-mono-code text-[#5ce0b8] outline-none max-w-[200px]"
          title="Switch active sprite sheet / bitmap"
        >
          {imageFiles.map((f) => (
            <option key={f.path} value={f.path}>
              {f.path}
            </option>
          ))}
        </select>
        <span className="text-[11px] font-mono-code text-slate-500 whitespace-nowrap shrink-0">
          {info.width}×{info.height} px
        </span>

        {/* 1x / @2x HiDPI Layer Controls (@2x is a walkit-only feature) */}
        {!summary.is_classic && (
          <div className="flex items-center gap-1 bg-[#0b0e14] border border-[#222a3a] rounded-md p-0.5 text-[11px] shrink-0">
            <button
              type="button"
              onClick={() => onSelectImagePath(info.base_1x_path)}
              className={`px-2 py-0.5 rounded font-mono-code ${
                !info.is_hi_dpi
                  ? "bg-[#1b2938] text-sky-300"
                  : "text-slate-500 hover:text-slate-200"
              }`}
              title="Edit 1x base bitmap (loaded by both Winamp 5 and walkit)"
            >
              1x
            </button>
            {info.has_hi_dpi && info.hi_dpi_path ? (
              <>
                <button
                  type="button"
                  onClick={() => onSelectImagePath(info.hi_dpi_path!)}
                  className={`px-2 py-0.5 rounded font-mono-code ${
                    info.is_hi_dpi
                      ? "bg-[#1a3330] text-[#5ce0b8]"
                      : "text-slate-500 hover:text-slate-200"
                  }`}
                  title={`Walkit-only feature: edit @2x HiDPI asset (${info.hi_dpi_path}). Winamp 5 ignores @2x files and uses the 1x fallback.`}
                >
                  @2x
                </button>
                <button
                  type="button"
                  onClick={() => {
                    const next = client.sync1xFrom2x(info.base_1x_path);
                    onSummaryChange(next);
                    onLivePixelMutated();
                    setReloadNonce((n) => n + 1);
                    onNotify("Downsampled @2x -> 1x cleanly");
                  }}
                  title="Sync 1x fallback from walkit-only @2x asset (area-averaged downsample for Winamp 5 and 1x displays)"
                  className="px-1.5 py-0.5 rounded text-slate-400 hover:text-[#5ce0b8] hover:bg-[#17202e]"
                >
                  2x→1x
                </button>
                <button
                  type="button"
                  onClick={() => {
                    const base = info.base_1x_path;
                    const next = client.removeHiDpi(base);
                    onSummaryChange(next);
                    onSelectImagePath(base);
                    setReloadNonce((n) => n + 1);
                    onNotify("Removed @2x companion");
                  }}
                  title="Remove walkit-only @2x companion file (keeps 1x base)"
                  className="p-0.5 rounded text-slate-500 hover:text-rose-300"
                >
                  <Trash2 className="w-3 h-3" />
                </button>
              </>
            ) : (
              <button
                type="button"
                onClick={() => {
                  const next = client.generate2xFrom1x(info.base_1x_path);
                  onSummaryChange(next);
                  if (info.hi_dpi_path) onSelectImagePath(info.hi_dpi_path);
                  setReloadNonce((n) => n + 1);
                  onNotify("Generated @2x HiDPI companion (walkit-only)");
                }}
                title="Walkit-only feature: create a @2x HiDPI companion (2x upscale). Winamp 5 ignores @2x files and uses the 1x fallback."
                className="px-2 py-0.5 rounded text-teal-300 hover:bg-[#162d2a] flex items-center gap-1"
              >
                <Sparkles className="w-3 h-3" />
                <span>+@2x</span>
              </button>
            )}
          </div>
        )}

        {!summary.is_classic && info.is_hi_dpi && (
          <span
            className="text-[10px] font-medium px-1.5 py-0.5 rounded bg-teal-500/15 text-teal-300 border border-teal-500/30 whitespace-nowrap shrink-0"
            title="@2x HiDPI assets are a walkit-only feature. Winamp 5 ignores @2x files and renders the 1x fallback."
          >
            Walkit only
          </span>
        )}

        {divergenceWarn && (
          <span
            className="text-[10.5px] px-2 py-0.5 rounded bg-amber-500/15 text-amber-300 border border-amber-500/35"
            title={divergenceWarn.message}
          >
            1x/2x drift
          </span>
        )}

        <div className="w-px h-4 bg-[#222938]" />

        {/* Undo / Redo */}
        <div className="flex items-center gap-0.5">
          <button
            type="button"
            disabled={undoCount === 0 && !summary.can_undo_project}
            onClick={handleUndo}
            title={
              preferProjectUndo && summary.undo_project_label
                ? `Undo: ${summary.undo_project_label} (${MOD_KEY}+Z)`
                : undoCount > 0
                  ? `Undo stroke (${MOD_KEY}+Z)`
                  : summary.undo_project_label
                    ? `Undo: ${summary.undo_project_label} (${MOD_KEY}+Z)`
                    : `Undo (${MOD_KEY}+Z)`
            }
            className="p-1 rounded hover:bg-[#1d2535] text-slate-300 disabled:opacity-30"
          >
            <Undo2 className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            disabled={redoCount === 0 && !summary.can_redo_project}
            onClick={handleRedo}
            title={
              preferProjectUndo && summary.redo_project_label
                ? `Redo: ${summary.redo_project_label} (${MOD_KEY}+Shift+Z)`
                : redoCount > 0
                  ? `Redo stroke (${MOD_KEY}+Shift+Z)`
                  : summary.redo_project_label
                    ? `Redo: ${summary.redo_project_label} (${MOD_KEY}+Shift+Z)`
                    : `Redo (${MOD_KEY}+Shift+Z)`
            }
            className="p-1 rounded hover:bg-[#1d2535] text-slate-300 disabled:opacity-30"
          >
            <Redo2 className="w-3.5 h-3.5" />
          </button>
        </div>

        {/* Zones Overlay + Lock to Zone */}
        {info.zones.length > 0 && (
          <div className="flex items-center gap-1">
            <div className="flex items-center bg-[#0b0e14] border border-[#222a3a] rounded-md p-0.5 text-[11px]">
              {(["all", "active", "none"] as ZoneOverlayMode[]).map((m) => (
                <button
                  key={m}
                  type="button"
                  onClick={() => setZoneOverlay(m)}
                  title={`Sprite zone boxes: ${m}`}
                  className={`px-1.5 py-0.5 rounded capitalize whitespace-nowrap ${
                    zoneOverlay === m
                      ? "bg-[#222a3a] text-amber-300"
                      : "text-slate-500 hover:text-slate-300"
                  }`}
                >
                  {m === "all" ? `Zones (${info.zones.length})` : m}
                </button>
              ))}
            </div>

            {activeZone && (
              <button
                type="button"
                onClick={() => setLockToZone((v) => !v)}
                title="Clamp all brush, fill, and shape strokes strictly inside the selected sprite zone"
                className={`flex items-center gap-1 px-2 py-0.5 rounded-md text-[11px] font-medium border whitespace-nowrap shrink-0 transition-colors ${
                  lockToZone
                    ? "bg-amber-500/20 text-amber-200 border-amber-400/50"
                    : "bg-[#151a24] text-slate-400 border-[#263044] hover:text-slate-200"
                }`}
              >
                {lockToZone ? <Lock className="w-3 h-3" /> : <Unlock className="w-3 h-3" />}
                <span>Lock Zone</span>
              </button>
            )}
          </div>
        )}

        {/* Winamp Special Tools: Region Maker (Classic) & 9-Slice (Modern) */}
        {info.region_section && (
          <button
            type="button"
            onClick={() => setRegionOpen((v) => !v)}
            title={`Auto-generate [${info.region_section}] polygon cutout in region.txt from this bitmap`}
            className={`flex items-center gap-1 px-2 py-0.5 rounded-md text-[11px] font-medium border whitespace-nowrap shrink-0 transition-colors ${
              regionOpen
                ? "bg-teal-500/20 text-teal-200 border-teal-400/50"
                : "bg-[#151c27] text-teal-300 border-[#274645] hover:bg-[#1a2730]"
            }`}
          >
            <Scissors className="w-3 h-3" />
            <span>Region Maker</span>
          </button>
        )}

        {!summary.is_classic && (
          <button
            type="button"
            onClick={() => setSlice9Open((v) => !v)}
            title="Generate 9-slice <bitmap> definitions & <grid> XML from this image"
            className={`flex items-center gap-1 px-2 py-0.5 rounded-md text-[11px] font-medium border whitespace-nowrap shrink-0 transition-colors ${
              slice9Open
                ? "bg-sky-500/20 text-sky-200 border-sky-400/50"
                : "bg-[#151c27] text-sky-300 border-[#26384d] hover:bg-[#1a2736]"
            }`}
          >
            <Grid3x3 className="w-3 h-3" />
            <span>9-Slice</span>
          </button>
        )}

        {/* Right Zoom + Pixel Grid */}
        <div className="ml-auto flex items-center gap-1">
          <button
            type="button"
            onClick={() => setShowGrid((g) => !g)}
            title="Toggle 1px grid at high zoom (>= 6x)"
            className={`p-1 rounded border ${
              showGrid
                ? "bg-[#1c2434] text-slate-200 border-[#324056]"
                : "bg-[#12161f] text-slate-500 border-[#222a3a]"
            }`}
          >
            <Grid className="w-3.5 h-3.5" />
          </button>
          <div className="flex items-center bg-[#0b0e14] border border-[#222a3a] rounded-md px-1 py-0.5 gap-0.5">
            <button
              type="button"
              onClick={() => setZoom((z) => Math.max(1, Number((z / 1.35).toFixed(2))))}
              title="Zoom out"
              className="p-0.5 text-slate-400 hover:text-white"
            >
              <ZoomOut className="w-3.5 h-3.5" />
            </button>
            <button
              type="button"
              onClick={() => {
                setZoom(4);
                setPan({ x: 0, y: 0 });
              }}
              title="Reset zoom & center"
              className="px-1.5 text-[11px] font-mono-code text-slate-300 min-w-[44px] text-center"
            >
              {Math.round(zoom * 100)}%
            </button>
            <button
              type="button"
              onClick={() => setZoom((z) => Math.min(48, Number((z * 1.35).toFixed(2))))}
              title="Zoom in (up to 4800%)"
              className="p-0.5 text-slate-400 hover:text-white"
            >
              <ZoomIn className="w-3.5 h-3.5" />
            </button>
          </div>
        </div>
      </div>

      {/* Main Split: Left Tool Rail + Canvas + Bottom Palette/Zone Bar */}
      <div className="flex-1 flex min-h-0 overflow-hidden relative">
        {/* Left Vertical Tool Rail */}
        <div className="w-11 shrink-0 bg-[#11151d] border-r border-[#222938] flex flex-col items-center py-2 gap-1 overflow-y-auto">
          {TOOLS.map((t) => {
            const Icon = t.icon;
            const active = tool === t.id;
            return (
              <button
                key={t.id}
                type="button"
                onClick={() => setTool(t.id)}
                title={`${t.label}${t.key ? ` (${t.key})` : ""}`}
                className={`w-8 h-8 rounded-lg flex items-center justify-center transition-colors ${
                  active
                    ? "bg-[#1a3c36] text-[#5ce0b8] ring-1 ring-[#4ae3b5]/50"
                    : "text-slate-400 hover:text-slate-100 hover:bg-[#1a2130]"
                }`}
              >
                <Icon className="w-4 h-4" />
              </button>
            );
          })}

          <div className="w-6 h-px bg-[#222938] my-1" />

          {/* Symmetry & Flip buttons */}
          <button
            type="button"
            onClick={() => setSymH((v) => !v)}
            title="Horizontal symmetry mirror (inside active zone or sheet)"
            className={`w-8 h-7 rounded-md flex items-center justify-center text-[10px] font-mono-code ${
              symH
                ? "bg-sky-500/20 text-sky-300 ring-1 ring-sky-400/40"
                : "text-slate-500 hover:text-slate-200 hover:bg-[#1a2130]"
            }`}
          >
            |↔|
          </button>
          <button
            type="button"
            onClick={() => setSymV((v) => !v)}
            title="Vertical symmetry mirror"
            className={`w-8 h-7 rounded-md flex items-center justify-center text-[10px] font-mono-code ${
              symV
                ? "bg-sky-500/20 text-sky-300 ring-1 ring-sky-400/40"
                : "text-slate-500 hover:text-slate-200 hover:bg-[#1a2130]"
            }`}
          >
            ↕
          </button>
          <button
            type="button"
            onClick={() => flipActiveRegion("h")}
            title={lockToZone && activeZone ? "Flip active zone horizontally" : "Flip sheet horizontally"}
            className="w-8 h-7 rounded-md flex items-center justify-center text-slate-400 hover:text-slate-100 hover:bg-[#1a2130]"
          >
            <FlipHorizontal2 className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={() => flipActiveRegion("v")}
            title={lockToZone && activeZone ? "Flip active zone vertically" : "Flip sheet vertically"}
            className="w-8 h-7 rounded-md flex items-center justify-center text-slate-400 hover:text-slate-100 hover:bg-[#1a2130]"
          >
            <FlipVertical2 className="w-3.5 h-3.5" />
          </button>
          <button
            type="button"
            onClick={clearActiveRegion}
            title={lockToZone && activeZone ? "Clear active zone" : "Clear entire sheet"}
            className="w-8 h-7 rounded-md flex items-center justify-center text-slate-500 hover:text-rose-300 hover:bg-rose-500/15"
          >
            <Trash2 className="w-3.5 h-3.5" />
          </button>
        </div>

        {/* Center Pixel Viewport */}
        <div className="flex-1 flex flex-col min-w-0 relative overflow-hidden">
          {/* Sub-bar: Brush size, color picker, swatches */}
          <div className="px-3 py-1.5 bg-[#10141c] border-b border-[#1e2533] flex flex-wrap items-center gap-2.5 text-[11.5px] shrink-0">
            <div className="flex items-center gap-1.5">
              <input
                type="color"
                value={colorHex.toLowerCase()}
                onChange={(e) => {
                  const hex = e.target.value.toUpperCase();
                  setColorHex(hex);
                  setRecentColors((prev) => [hex, ...prev.filter((c) => c !== hex)].slice(0, 12));
                }}
                className="swatch-input w-6 h-6"
                title="Active paint color"
              />
              <input
                type="text"
                value={colorHex}
                onChange={(e) => setColorHex(e.target.value.toUpperCase())}
                className="w-[70px] bg-[#0b0e14] border border-[#242c3c] rounded px-1.5 py-0.5 text-[11px] font-mono-code text-slate-200 outline-none"
              />
            </div>

            {!summary.is_classic && (
              <div className="flex items-center gap-1 text-slate-400">
                <span className="text-[10.5px]">Alpha</span>
                <input
                  type="range"
                  min={0}
                  max={255}
                  value={colorAlpha}
                  onChange={(e) => setColorAlpha(Number(e.target.value))}
                  className="w-16 accent-[#4ae3b5]"
                />
                <span className="font-mono-code text-[10.5px] w-7">{colorAlpha}</span>
              </div>
            )}

            <div className="flex items-center gap-1 text-slate-400">
              <span className="text-[10.5px]">Size</span>
              <input
                type="range"
                min={1}
                max={16}
                value={brushSize}
                onChange={(e) => setBrushSize(Number(e.target.value))}
                className="w-16 accent-[#4ae3b5]"
              />
              <span className="font-mono-code text-[10.5px] w-6">{brushSize}px</span>
            </div>

            {tool === "eraser" && !summary.is_classic && (
              <label className="flex items-center gap-1 text-[11px] text-slate-400 cursor-pointer">
                <input
                  type="checkbox"
                  checked={classicMagentaErase}
                  onChange={(e) => setClassicMagentaErase(e.target.checked)}
                  className="accent-[#4ae3b5]"
                />
                <span>Magenta #FF00FF</span>
              </label>
            )}

            {/* Quick Swatches */}
            <div className="flex items-center gap-1 ml-auto flex-wrap">
              {CLASSIC_SWATCHES.map((sw) => (
                <button
                  key={sw}
                  type="button"
                  onClick={() => {
                    setColorHex(sw);
                    setColorAlpha(255);
                    if (tool === "eraser" || tool === "select") setTool("pencil");
                  }}
                  style={{ backgroundColor: sw }}
                  title={
                    sw === "#FF00FF"
                      ? "#FF00FF (Winamp Classic transparent cutout key color)"
                      : sw
                  }
                  className={`w-4 h-4 rounded-sm border transition-transform hover:scale-110 ${
                    colorHex.toUpperCase() === sw
                      ? "border-white ring-1 ring-[#4ae3b5]"
                      : "border-white/25"
                  }`}
                />
              ))}
            </div>
          </div>

          {/* Compatibility Notice Banner for legacy or version-limited sprite sheets */}
          {info.compat && (
            <div className="px-3 py-1.5 bg-amber-500/10 border-b border-amber-500/30 flex items-center gap-2 text-[11.5px] text-amber-200 shrink-0">
              <AlertTriangle className="w-3.5 h-3.5 text-amber-400 shrink-0" />
              <span className="font-mono-code text-[10.5px] font-semibold px-1.5 py-0.5 rounded bg-amber-500/20 border border-amber-500/35 shrink-0">
                {info.compat.badge}
              </span>
              <span className="text-amber-100/90 truncate" title={info.compat.note}>
                {info.compat.note}
              </span>
            </div>
          )}

          {/* Interactive Pixel Canvas Viewport */}
          <div
            ref={setViewportRef}
            onMouseDown={(e) => {
              if (spacePanning || e.button === 1) {
                e.preventDefault();
                panDragRef.current = {
                  startX: e.clientX,
                  startY: e.clientY,
                  origX: pan.x,
                  origY: pan.y,
                };
              }
            }}
            onMouseMove={(e) => {
              if (panDragRef.current) {
                setPan({
                  x: panDragRef.current.origX + (e.clientX - panDragRef.current.startX),
                  y: panDragRef.current.origY + (e.clientY - panDragRef.current.startY),
                });
              }
            }}
            onMouseUp={() => {
              panDragRef.current = null;
            }}
            className={`flex-1 relative overflow-hidden touch-none canvas-backdrop-dots ${
              spacePanning ? "cursor-grab active:cursor-grabbing" : ""
            }`}
          >
            <div
              style={{ transform: `translate(${pan.x}px, ${pan.y}px)` }}
              className="min-w-full min-h-full flex items-center justify-center p-10"
            >
              <div
                style={{ width: dispW, height: dispH }}
                className="relative canvas-backdrop-checker shadow-[0_14px_48px_rgba(0,0,0,0.65)] ring-1 ring-white/15"
              >
                <canvas
                  ref={canvasRef}
                  style={{ width: dispW, height: dispH }}
                  className={`block pixelated ${
                    spacePanning
                      ? "cursor-grab"
                      : tool === "select"
                        ? "cursor-pointer"
                        : tool === "eyedropper"
                          ? "cursor-crosshair"
                          : "cursor-crosshair"
                  }`}
                  onMouseDown={(e) => {
                    if (spacePanning || e.button !== 0) return;
                    const pt = getPixelCoords(e);

                    // Alt+Click samples color in any tool
                    if (e.altKey || tool === "eyedropper") {
                      sampleColor(pt.x, pt.y);
                      return;
                    }

                    if (tool === "select") {
                      // Pick the smallest zone covering this coordinate
                      const x1 = pt.x / zoneMult;
                      const y1 = pt.y / zoneMult;
                      const hits = info.zones
                        .filter(
                          (z) => x1 >= z.x && x1 < z.x + z.w && y1 >= z.y && y1 < z.y + z.h
                        )
                        .sort((a, b) => a.w * a.h - b.w * b.h);
                      const nextZone = hits[0]?.id ?? null;
                      setActiveZoneId(nextZone);
                      onActiveZoneChange?.(nextZone);
                      return;
                    }

                    const col = currentRgba();
                    if (tool === "fill") {
                      floodFill(pt.x, pt.y, col);
                      return;
                    }

                    const px = pixelsRef.current;
                    if (!px) return;
                    pushUndoSnapshot(px);
                    drawingRef.current = {
                      active: true,
                      lastX: pt.x,
                      lastY: pt.y,
                      startX: pt.x,
                      startY: pt.y,
                      snapshot: new Uint8ClampedArray(px),
                      previewPts: null,
                    };

                    if (tool === "pencil" || tool === "eraser") {
                      stampPixel(px, pt.x, pt.y, col);
                      redrawCanvas();
                      commitPixels(true);
                    }
                  }}
                  onMouseMove={(e) => {
                    const pt = getPixelCoords(e);
                    const px = pixelsRef.current;
                    if (px) {
                      const idx = (pt.y * dimsRef.current.w + pt.x) * 4;
                      const genex = info.is_genex
                        ? client.genexSlotAt(
                            Math.floor(pt.x / zoneMult),
                            Math.floor(pt.y / zoneMult)
                          )
                        : null;
                      setHoverPx({
                        x: pt.x,
                        y: pt.y,
                        rgba: [px[idx], px[idx + 1], px[idx + 2], px[idx + 3]],
                        genex,
                      });
                    }

                    if (!drawingRef.current.active || !px) return;
                    const col = currentRgba();
                    if (tool === "pencil" || tool === "eraser") {
                      const line = bresenhamLine(
                        drawingRef.current.lastX,
                        drawingRef.current.lastY,
                        pt.x,
                        pt.y
                      );
                      for (const [lx, ly] of line) {
                        stampPixel(px, lx, ly, col);
                      }
                      drawingRef.current.lastX = pt.x;
                      drawingRef.current.lastY = pt.y;
                      redrawCanvas();
                      commitPixels(true);
                    } else if (
                      tool === "line" ||
                      tool === "rect" ||
                      tool === "fillrect" ||
                      tool === "ellipse"
                    ) {
                      const pts = buildShapePoints(
                        tool,
                        drawingRef.current.startX,
                        drawingRef.current.startY,
                        pt.x,
                        pt.y
                      );
                      drawingRef.current.previewPts = pts;
                      redrawCanvas(pts, col);
                    }
                  }}
                  onMouseUp={() => {
                    if (!drawingRef.current.active) return;
                    const px = pixelsRef.current;
                    if (px && drawingRef.current.previewPts) {
                      const col = currentRgba();
                      for (const [sx, sy] of drawingRef.current.previewPts) {
                        stampPixel(px, sx, sy, col);
                      }
                      redrawCanvas();
                    }
                    drawingRef.current.active = false;
                    drawingRef.current.previewPts = null;
                    commitPixels(false);
                  }}
                  onMouseLeave={() => {
                    setHoverPx(null);
                    if (drawingRef.current.active) {
                      drawingRef.current.active = false;
                      drawingRef.current.previewPts = null;
                      commitPixels(false);
                    }
                  }}
                />

                {/* 1px Grid Overlay when zoomed >= 6x */}
                {showGrid && zoom >= 6 && (
                  <div
                    className="pointer-events-none absolute inset-0"
                    style={{
                      backgroundImage: `linear-gradient(to right, rgba(255,255,255,0.08) 1px, transparent 1px), linear-gradient(to bottom, rgba(255,255,255,0.08) 1px, transparent 1px)`,
                      backgroundSize: `${zoom}px ${zoom}px`,
                    }}
                  />
                )}

                {/* Dim Outside Active Zone when Lock to Zone is enabled */}
                {lockToZone && activeZone && (
                  <div className="pointer-events-none absolute inset-0 overflow-hidden">
                    <div
                      style={{
                        left: activeZone.x * zoneMult * zoom,
                        top: activeZone.y * zoneMult * zoom,
                        width: activeZone.w * zoneMult * zoom,
                        height: activeZone.h * zoneMult * zoom,
                        boxShadow: "0 0 0 9999px rgba(8, 10, 15, 0.7)",
                      }}
                      className="absolute border-2 border-amber-400"
                    />
                  </div>
                )}

                {/* Sprite Zone Overlay Boxes */}
                {zoneOverlay !== "none" && info.zones.length > 0 && (
                  <div className="pointer-events-none absolute inset-0 overflow-hidden">
                    {info.zones.map((z) => {
                      const isSel = activeZone?.id === z.id;
                      if (zoneOverlay === "active" && !isSel) return null;
                      return (
                        <div
                          key={z.id}
                          style={{
                            left: z.x * zoneMult * zoom,
                            top: z.y * zoneMult * zoom,
                            width: Math.max(2, z.w * zoneMult * zoom),
                            height: Math.max(2, z.h * zoneMult * zoom),
                          }}
                          className={`absolute transition-colors ${
                            isSel
                              ? "border-2 border-amber-400 bg-amber-400/15 z-10"
                              : "border border-amber-300/45 bg-amber-300/[0.04]"
                          }`}
                        />
                      );
                    })}
                  </div>
                )}
              </div>
            </div>

            {/* Region Maker Floating Card */}
            {regionOpen && info.region_section && (
              <div className="absolute top-3 right-3 z-30 w-80 bg-[#141923] border border-[#2d384f] rounded-xl shadow-2xl p-3.5 space-y-2.5">
                <div className="flex items-center justify-between">
                  <span className="text-[12.5px] font-semibold text-[#5ce0b8]">
                    Winamp Region Maker [{info.region_section}]
                  </span>
                  <button
                    type="button"
                    onClick={() => setRegionOpen(false)}
                    className="text-slate-500 hover:text-white text-[11px]"
                  >
                    Close
                  </button>
                </div>
                <p className="text-[11px] text-slate-400 leading-relaxed">
                  Traces every non-key pixel into exact <code className="text-slate-200">NumPoints</code> /{" "}
                  <code className="text-slate-200">PointList</code> cutout polygons in{" "}
                  <code className="text-slate-200">region.txt</code>.
                </p>
                <div className="flex items-center gap-3">
                  <label className="flex items-center gap-1.5 text-[11px] text-slate-300">
                    <span>Key Color</span>
                    <input
                      type="color"
                      value={regionKeyHex.toLowerCase()}
                      onChange={(e) => setRegionKeyHex(e.target.value.toUpperCase())}
                      className="swatch-input w-5 h-5"
                    />
                  </label>
                  <label className="flex items-center gap-1.5 text-[11px] text-slate-300 flex-1">
                    <span>Tol {regionTol}</span>
                    <input
                      type="range"
                      min={0}
                      max={64}
                      value={regionTol}
                      onChange={(e) => setRegionTol(Number(e.target.value))}
                      className="flex-1 accent-[#4ae3b5]"
                    />
                  </label>
                </div>
                <div className="flex items-center gap-2">
                  <button
                    type="button"
                    onClick={() => {
                      if (!pixelsRef.current) return;
                      const [kr, kg, kb] = hexToRgba(regionKeyHex);
                      const res = client.generateRegionFromRgba(
                        info.path,
                        dimsRef.current.w,
                        dimsRef.current.h,
                        pixelsRef.current,
                        [kr, kg, kb],
                        regionTol,
                        false
                      );
                      setRegionPreview(res);
                    }}
                    className="px-2.5 py-1 rounded-md bg-[#1a2232] hover:bg-[#232e44] border border-[#324056] text-[11.5px] text-slate-200"
                  >
                    Preview
                  </button>
                  <button
                    type="button"
                    onClick={() => {
                      if (!pixelsRef.current) return;
                      const [kr, kg, kb] = hexToRgba(regionKeyHex);
                      const res = client.generateRegionFromRgba(
                        info.path,
                        dimsRef.current.w,
                        dimsRef.current.h,
                        pixelsRef.current,
                        [kr, kg, kb],
                        regionTol,
                        true
                      );
                      setRegionPreview(res);
                      onSummaryChange(client.summary());
                      onLivePixelMutated();
                      onNotify(`Applied [${res.section}] (${res.rect_count} strips) to region.txt`);
                    }}
                    className="px-2.5 py-1 rounded-md bg-[#1a433b] hover:bg-[#21554b] border border-[#368875] text-[11.5px] text-[#e6fff7] font-medium"
                  >
                    Apply to region.txt
                  </button>
                </div>
                {regionPreview && (
                  <div className="bg-[#0b0e14] border border-[#222a3a] rounded p-2 text-[10.5px] font-mono-code text-slate-300 max-h-32 overflow-y-auto whitespace-pre-wrap">
                    {regionPreview.rect_count > 0
                      ? `${regionPreview.rect_count} polygon strips\n${regionPreview.body.slice(0, 400)}`
                      : "Full rectangle (no transparent/key pixels found)"}
                  </div>
                )}
              </div>
            )}

            {/* Modern 9-Slice Generator Card */}
            {slice9Open && !summary.is_classic && (
              <div className="absolute top-3 right-3 z-30 w-80 bg-[#141923] border border-[#2d384f] rounded-xl shadow-2xl p-3.5 space-y-2.5">
                <div className="flex items-center justify-between">
                  <span className="text-[12.5px] font-semibold text-sky-300">
                    9-Slice &lt;grid&gt; Generator
                  </span>
                  <button
                    type="button"
                    onClick={() => setSlice9Open(false)}
                    className="text-slate-500 hover:text-white text-[11px]"
                  >
                    Close
                  </button>
                </div>
                <div className="grid grid-cols-2 gap-2">
                  <label className="space-y-1 text-[11px] text-slate-400">
                    <span>ID Prefix</span>
                    <input
                      value={slice9Prefix}
                      onChange={(e) => setSlice9Prefix(e.target.value)}
                      className="w-full bg-[#0b0e14] border border-[#263044] rounded px-2 py-1 text-[11.5px] font-mono-code text-slate-200 outline-none"
                    />
                  </label>
                  <label className="space-y-1 text-[11px] text-slate-400">
                    <span>Corner Border (px)</span>
                    <input
                      type="number"
                      min={1}
                      max={64}
                      value={slice9Border}
                      onChange={(e) => setSlice9Border(Number(e.target.value))}
                      className="w-full bg-[#0b0e14] border border-[#263044] rounded px-2 py-1 text-[11.5px] font-mono-code text-slate-200 outline-none"
                    />
                  </label>
                </div>
                <button
                  type="button"
                  onClick={() => {
                    const w1 = Math.max(3, Math.round(dimsRef.current.w / zoneMult));
                    const h1 = Math.max(3, Math.round(dimsRef.current.h / zoneMult));
                    const res = client.generate9Slice(
                      info.base_1x_path,
                      slice9Prefix.trim() || "panel.bg",
                      w1,
                      h1,
                      slice9Border
                    );
                    setSlice9Xml(res.xml);
                    onSummaryChange(client.summary());
                    onNotify(`Inserted 9 <bitmap> slices for "${slice9Prefix}"`);
                  }}
                  className="w-full py-1.5 rounded-md bg-[#1a3c4d] hover:bg-[#224d63] border border-[#387594] text-[12px] text-sky-100 font-medium"
                >
                  Insert 9 Bitmaps into XML
                </button>
                {slice9Xml && (
                  <div className="space-y-1">
                    <pre className="bg-[#0b0e14] border border-[#222a3a] rounded p-2 text-[10.5px] font-mono-code text-amber-200 overflow-x-auto">
                      {slice9Xml}
                    </pre>
                    <button
                      type="button"
                      onClick={async () => {
                        await copyToClipboard(slice9Xml);
                        onNotify("Copied <grid> XML snippet");
                      }}
                      className="flex items-center gap-1 text-[11px] text-[#4ae3b5] hover:underline"
                    >
                      <Copy className="w-3 h-3" /> Copy &lt;grid&gt; snippet
                    </button>
                  </div>
                )}
              </div>
            )}
          </div>

          {/* Bottom Context Strip: Fixed single-line height so canvas never jumps */}
          <div className="h-8 px-3 bg-[#11151d] border-t border-[#222938] flex flex-nowrap items-center gap-3 text-[11.5px] shrink-0 overflow-hidden whitespace-nowrap">
            {hoverPx ? (
              <div className="flex items-center gap-2 font-mono-code tabular-nums text-slate-300 shrink-0">
                <span className="inline-block min-w-[74px]">
                  ({hoverPx.x}, {hoverPx.y})
                </span>
                <span
                  className="w-3 h-3 rounded-sm border border-white/30 inline-block shrink-0"
                  style={{
                    backgroundColor: `rgba(${hoverPx.rgba[0]},${hoverPx.rgba[1]},${hoverPx.rgba[2]},${hoverPx.rgba[3] / 255})`,
                  }}
                />
                <span className="text-slate-400 inline-block min-w-[104px]">
                  {rgbaToHex(hoverPx.rgba[0], hoverPx.rgba[1], hoverPx.rgba[2])} a={hoverPx.rgba[3]}
                </span>
                {hoverPx.genex && (
                  <span className="px-1.5 py-0.5 rounded bg-amber-500/15 text-amber-300 border border-amber-500/30 truncate max-w-[200px]">
                    #{hoverPx.genex.index}: {hoverPx.genex.name}
                  </span>
                )}
              </div>
            ) : (
              <span className="text-slate-500 truncate min-w-0">
                {ALT_KEY}+Click: pick color · Space+Drag: pan · Pinch / {MOD_KEY}+Scroll: zoom
              </span>
            )}

            {activeZone && (
              <div className="ml-auto flex items-center gap-2 min-w-0 overflow-hidden">
                <span className="px-1.5 py-0.5 rounded bg-amber-500/15 text-amber-300 font-mono-code text-[11px] shrink-0">
                  {activeZone.id} ({activeZone.x},{activeZone.y} {activeZone.w}×{activeZone.h})
                </span>
                {(() => {
                  const hasNonUrlSummary =
                    activeZone.summary &&
                    !activeZone.summary.startsWith("/") &&
                    !activeZone.summary.startsWith("http");
                  const desc = hasNonUrlSummary
                    ? `${activeZone.label}: ${activeZone.summary}`
                    : activeZone.label;
                  return (
                    <span className="text-slate-400 truncate min-w-0" title={desc}>
                      {desc}
                    </span>
                  );
                })()}
                {summary.is_classic && (
                  <button
                    type="button"
                    onClick={() => onOpenDocsTarget("classic", info.base_1x_path, activeZone.id)}
                    className="text-sky-300 hover:text-sky-200 flex items-center gap-1 shrink-0"
                  >
                    <BookOpen className="w-3 h-3" />
                    <span>Sheet Docs</span>
                  </button>
                )}
              </div>
            )}
          </div>
        </div>
      </div>
    </div>
  );
};
