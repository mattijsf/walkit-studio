// SPDX-License-Identifier: GPL-3.0-or-later

import React, { useCallback, useEffect, useRef, useState } from "react";
import {
  AlertTriangle,
  CheckCircle2,
  Loader2,
  PanelLeft,
  PanelRight,
  RotateCcw,
  Smartphone,
  Upload,
  X,
} from "lucide-react";

import { bootStudioClient, type StudioClient } from "./lib/engine";
import { findRemoteTemplate } from "./lib/remoteTemplates";
import {
  clearLaunchQueryParams,
  clearSession,
  downloadBytes,
  loadSession,
  loadUiPrefs,
  normalizeMode,
  parseLaunchOptions,
  patchUiPrefs,
  readHandoff,
  saveSession,
  type SessionEditorState,
} from "./lib/session";
import type {
  ContainerInfo,
  ObjectInspection,
  PlayerState,
  ProjectSummary,
  Rect,
  StudioMode,
  TemplateEntry,
  TreeNode,
} from "./types/studio";

import { TopBar } from "./components/TopBar";
import { FileExplorer } from "./components/FileExplorer";
import { StageCanvas } from "./components/StageCanvas";
import { InspectorPanel } from "./components/InspectorPanel";
import { PixelStudio } from "./components/PixelStudio";
import { CursorStudio } from "./components/CursorStudio";
import { CodeStudio } from "./components/CodeStudio";
import { DebugStudio } from "./components/DebugStudio";
import { CommandPalette } from "./components/CommandPalette";
import { ThemeEditorModal } from "./components/ThemeEditorModal";
import { DocsModal } from "./components/DocsModal";
import { OpenUrlModal } from "./components/OpenUrlModal";
import { ConfirmDialog, type ConfirmDialogRequest } from "./components/ConfirmDialog";

function pickDefaultTextFile(summary: ProjectSummary): string {
  const names = summary.files.map((f) => f.path);
  return (
    names.find((p) => p.toLowerCase() === "skin.xml") ||
    names.find((p) => p.toLowerCase() === "viscolor.txt") ||
    names.find((p) => p.toLowerCase() === "pledit.txt") ||
    summary.files.find(
      (f) => f.kind === "xml" || f.kind === "maki" || f.kind === "config" || f.kind === "text"
    )?.path ||
    ""
  );
}

function pickDefaultImageFile(summary: ProjectSummary): string {
  const imgs = summary.files.filter((f) => f.kind === "image" && !f.is_hi_dpi);
  if (summary.is_classic) {
    return (
      imgs.find((f) => f.path.toLowerCase() === "cbuttons.bmp")?.path ||
      imgs.find((f) => f.path.toLowerCase() === "main.bmp")?.path ||
      imgs[0]?.path ||
      ""
    );
  }
  return imgs[0]?.path || "";
}

export const App: React.FC = () => {
  const [client, setClient] = useState<StudioClient | null>(null);
  const [bootStatus, setBootStatus] = useState("Loading walkit engine & WebAssembly core...");
  const [bootError, setBootError] = useState<string | null>(null);

  const [templates, setTemplates] = useState<TemplateEntry[]>([]);
  const [summary, setSummary] = useState<ProjectSummary | null>(null);
  const [playerState, setPlayerState] = useState<PlayerState | null>(null);
  const [windowTrees, setWindowTrees] = useState<Record<number, TreeNode | null>>({});

  const [mode, setMode] = useState<StudioMode>("stage");
  const [currentTemplate, setCurrentTemplate] = useState("starter_2x");
  const [densityScale, setDensityScale] = useState<1 | 2>(
    () => (loadUiPrefs().densityScale === 1 ? 1 : 2)
  );
  const [pickMode, setPickMode] = useState(() => loadUiPrefs().pickMode ?? false);
  const [showBounds, setShowBounds] = useState(() => loadUiPrefs().showBounds ?? false);
  const [hideMain, setHideMain] = useState(false);
  const [appActive, setAppActive] = useState(true);

  // Active files across editors
  const [activeCodeFile, setActiveCodeFile] = useState("");
  const [openCodeTabs, setOpenCodeTabs] = useState<string[]>([]);
  const [codeJumpLine, setCodeJumpLine] = useState<number | null>(null);
  const [activePaintFile, setActivePaintFile] = useState("");
  const [activePaintZoneId, setActivePaintZoneId] = useState<string | null>(null);
  const [activePaintLockZone, setActivePaintLockZone] = useState(false);
  const [activeCursorFile, setActiveCursorFile] = useState<string | null>(null);

  // Live selection & hover
  const [inspection, setInspection] = useState<ObjectInspection | null>(null);
  const [hoveredObj, setHoveredObj] = useState<{ windowId: number; objId: number } | null>(null);
  const [highlightDrawRect, setHighlightDrawRect] = useState<{
    windowId: number;
    rect: Rect;
  } | null>(null);
  const [replayLimit, setReplayLimit] = useState<{
    windowId: number;
    maxCmds: number;
  } | null>(null);

  // Responsive viewport detection + collapsible resizable panels
  const [isMobile, setIsMobile] = useState(
    () => typeof window !== "undefined" && window.innerWidth < 768
  );
  const [mobileNoticeDismissed, setMobileNoticeDismissed] = useState(
    () => loadUiPrefs().mobileNoticeDismissed ?? false
  );
  const [leftOpen, setLeftOpen] = useState(() => {
    if (typeof window !== "undefined" && window.innerWidth < 768) return false;
    return loadUiPrefs().leftOpen ?? true;
  });
  const [rightOpen, setRightOpen] = useState(() => {
    if (typeof window !== "undefined" && window.innerWidth < 768) return false;
    const saved = loadUiPrefs().rightOpen;
    if (typeof saved === "boolean") return saved;
    return typeof window === "undefined" || window.innerWidth >= 1024;
  });
  const [leftWidth, setLeftWidth] = useState(() => loadUiPrefs().leftWidth ?? 252);
  const [rightWidth, setRightWidth] = useState(() => loadUiPrefs().rightWidth ?? 332);

  useEffect(() => {
    patchUiPrefs({
      densityScale,
      pickMode,
      showBounds,
      mobileNoticeDismissed,
      leftWidth,
      rightWidth,
      ...(isMobile ? {} : { leftOpen, rightOpen }),
    });
  }, [
    densityScale,
    pickMode,
    showBounds,
    mobileNoticeDismissed,
    leftOpen,
    rightOpen,
    leftWidth,
    rightWidth,
    isMobile,
  ]);

  useEffect(() => {
    if (typeof window === "undefined") return;
    const mq = window.matchMedia("(max-width: 767px)");
    const onChange = (e: MediaQueryListEvent) => {
      setIsMobile(e.matches);
      if (e.matches) {
        setLeftOpen(false);
        setRightOpen(false);
      }
    };
    mq.addEventListener("change", onChange);
    return () => mq.removeEventListener("change", onChange);
  }, []);

  // Modals
  const [paletteOpen, setPaletteOpen] = useState(false);
  const [themeEditorOpen, setThemeEditorOpen] = useState(false);
  const [urlModalOpen, setUrlModalOpen] = useState(false);
  const [confirmRequest, setConfirmRequest] = useState<ConfirmDialogRequest | null>(null);
  const [docsModal, setDocsModal] = useState<{
    open: boolean;
    tab: "xml" | "maki" | "classic" | "cursors";
    query: string;
    zoneId: string;
  }>({ open: false, tab: "xml", query: "", zoneId: "" });

  // Drag-and-drop overlay & toast
  const [dragActive, setDragActive] = useState(false);
  const [toast, setToast] = useState<string | null>(null);
  const [saveLabel, setSaveLabel] = useState("Saved");
  const [frameVersion, setFrameVersion] = useState(0);
  const [projectRev, setProjectRev] = useState(0);
  const [preferProjectUndo, setPreferProjectUndo] = useState(true);

  const archiveInputRef = useRef<HTMLInputElement>(null);
  const saveTimerRef = useRef<number | null>(null);
  const toastTimerRef = useRef<number | null>(null);
  const sourceKeyRef = useRef<string>("default");
  const hasEditsRef = useRef(false);
  const sessionReadyRef = useRef(false);
  const pendingSaveRef = useRef(false);
  const sessionSnapshotRef = useRef<{
    client: StudioClient | null;
    summary: ProjectSummary | null;
    template: string;
    mode: StudioMode;
    activeFile: string;
    editorState: SessionEditorState;
  }>({
    client: null,
    summary: null,
    template: "starter_2x",
    mode: "stage",
    activeFile: "",
    editorState: {},
  });
  sessionSnapshotRef.current = {
    client,
    summary,
    template: currentTemplate,
    mode,
    activeFile:
      mode === "paint"
        ? activeCursorFile || activePaintFile
        : activeCodeFile || activePaintFile,
    editorState: {
      openCodeTabs,
      activeCodeFile,
      activePaintFile,
      activePaintZoneId,
      activeCursorFile,
      hideMain,
    },
  };

  const notify = useCallback((msg: string) => {
    setToast(msg);
    if (toastTimerRef.current) window.clearTimeout(toastTimerRef.current);
    toastTimerRef.current = window.setTimeout(() => setToast(null), 3200);
  }, []);

  const refreshTreesFromClient = useCallback((c: StudioClient, s: ProjectSummary) => {
    const nextTrees: Record<number, TreeNode | null> = {};
    for (const w of s.windows) {
      nextTrees[w.id] = c.windowTree(w.id);
    }
    setWindowTrees(nextTrees);
  }, []);

  const flushSessionSave = useCallback(
    async (override?: {
      client?: StudioClient;
      summary?: ProjectSummary;
      template?: string;
      mode?: StudioMode;
      activeFile?: string;
      sourceKey?: string;
      editorState?: SessionEditorState;
    }) => {
      if (saveTimerRef.current) {
        window.clearTimeout(saveTimerRef.current);
        saveTimerRef.current = null;
      }
      const snap = sessionSnapshotRef.current;
      const c = override?.client ?? snap.client;
      const s = override?.summary ?? snap.summary;
      if (!c || !s) return;
      pendingSaveRef.current = false;
      try {
        const bytes = c.exportSessionZip();
        await saveSession(
          s.name,
          override?.template ?? snap.template,
          override?.mode ?? snap.mode,
          override?.activeFile ?? snap.activeFile,
          bytes,
          override?.sourceKey ?? sourceKeyRef.current,
          override?.editorState ?? snap.editorState,
          hasEditsRef.current
        );
        setSaveLabel("Saved");
      } catch {
        setSaveLabel("Unsaved");
      }
    },
    []
  );

  const scheduleSessionSave = useCallback(
    (delayMs = 300) => {
      pendingSaveRef.current = true;
      setSaveLabel("Saving...");
      if (saveTimerRef.current) window.clearTimeout(saveTimerRef.current);
      saveTimerRef.current = window.setTimeout(() => {
        void flushSessionSave();
      }, delayMs);
    },
    [flushSessionSave]
  );

  // Flush any pending session write immediately if the page is hidden or unloaded (refresh / mobile background)
  useEffect(() => {
    const flushIfNeeded = () => {
      if (sessionReadyRef.current && pendingSaveRef.current) {
        void flushSessionSave();
      }
    };
    const onVisibilityChange = () => {
      if (document.visibilityState === "hidden") flushIfNeeded();
    };
    window.addEventListener("pagehide", flushIfNeeded);
    window.addEventListener("beforeunload", flushIfNeeded);
    document.addEventListener("visibilitychange", onVisibilityChange);
    return () => {
      window.removeEventListener("pagehide", flushIfNeeded);
      window.removeEventListener("beforeunload", flushIfNeeded);
      document.removeEventListener("visibilitychange", onVisibilityChange);
    };
  }, [flushSessionSave]);

  // Persist tab / open-tabs / active-file / zone state so refresh lands back on the exact editor view
  useEffect(() => {
    if (!sessionReadyRef.current) return;
    scheduleSessionSave(400);
  }, [
    mode,
    openCodeTabs,
    activeCodeFile,
    activePaintFile,
    activePaintZoneId,
    activeCursorFile,
    hideMain,
    scheduleSessionSave,
  ]);

  const syncProjectState = useCallback(
    (c: StudioClient, nextSummary: ProjectSummary, resetFiles = false) => {
      sessionSnapshotRef.current.client = c;
      sessionSnapshotRef.current.summary = nextSummary;
      setSummary(nextSummary);
      setPlayerState(c.playerState());
      refreshTreesFromClient(c, nextSummary);
      setFrameVersion((v) => v + 1);
      if (resetFiles) {
        const defText = pickDefaultTextFile(nextSummary);
        const defImg = pickDefaultImageFile(nextSummary);
        setActiveCodeFile(defText);
        setOpenCodeTabs(defText ? [defText] : []);
        setActivePaintFile(defImg);
        setActivePaintZoneId(null);
        setActiveCursorFile(null);
        setInspection(null);
        setHoveredObj(null);
        setHideMain(false);
        setProjectRev((r) => r + 1);
      }
      scheduleSessionSave(300);
    },
    [refreshTreesFromClient, scheduleSessionSave]
  );

  // Boot WASM engine + handle URL params / handoff / IndexedDB restore
  useEffect(() => {
    let cancelled = false;
    async function boot() {
      try {
        const opts = parseLaunchOptions();
        if (opts.resetSession) {
          await clearSession();
          clearLaunchQueryParams(["reset"]);
        }

        const handoff = opts.handoffKey ? readHandoff(opts.handoffKey) : null;
        if (opts.handoffKey) {
          clearLaunchQueryParams(["handoff"]);
        }
        let targetMode = opts.mode || handoff?.mode;
        let targetFile = opts.file || handoff?.file;
        let targetTemplate = opts.template || handoff?.template;
        let skinName = opts.explicitName || handoff?.name;
        let skinBytes = handoff?.bytes;
        const fileContent = handoff?.fileContent;

        const remoteTpl = !opts.skinUrl ? findRemoteTemplate(targetTemplate) : undefined;
        const effectiveSkinUrl = opts.skinUrl || remoteTpl?.url;
        const effectiveSkinName = skinName || remoteTpl?.name;

        const launchSourceKey = opts.handoffKey
          ? `handoff:${opts.handoffKey}`
          : opts.skinUrl
            ? `url:${opts.skinUrl}`
            : targetTemplate
              ? `template:${targetTemplate}`
              : null;

        let restoredFromSession = false;
        let restoredEditorState: SessionEditorState | undefined;
        let resolvedSourceKey = launchSourceKey || "default";

        const wasmPromise = bootStudioClient();
        let remoteBytesPromise: Promise<void> = Promise.resolve();

        if (!skinBytes && !opts.resetSession && !opts.handoffKey) {
          remoteBytesPromise = (async () => {
            const saved = await loadSession();
            const canRestoreSaved =
              !!(saved && saved.zipBytes && saved.zipBytes.length > 0) &&
              (launchSourceKey === null || saved.sourceKey === launchSourceKey);

            if (canRestoreSaved && saved) {
              restoredFromSession = true;
              restoredEditorState = saved.editorState;
              hasEditsRef.current = !!saved.hasEdits;
              resolvedSourceKey = saved.sourceKey || launchSourceKey || "default";
              setBootStatus(`Restoring previous session (${saved.name})...`);
              skinName = saved.name;
              skinBytes = new Uint8Array(saved.zipBytes);
              if (!targetMode) targetMode = normalizeMode(saved.mode);
              if (!targetFile && saved.activeFile) targetFile = saved.activeFile;
              if (saved.template) targetTemplate = saved.template;
            } else if (effectiveSkinUrl) {
              setBootStatus(`Fetching ${effectiveSkinName || effectiveSkinUrl}...`);
              const res = await fetch(effectiveSkinUrl);
              if (!res.ok) {
                throw new Error(
                  `Failed to fetch skin (${res.status} ${res.statusText}): ${effectiveSkinUrl}`
                );
              }
              const buf = await res.arrayBuffer();
              const cleanPath = effectiveSkinUrl.split("?")[0].split("#")[0];
              const seg = cleanPath.substring(cleanPath.lastIndexOf("/") + 1);
              skinName = effectiveSkinName || decodeURIComponent(seg || "skin.wal");
              skinBytes = new Uint8Array(buf);
            }
          })();
        } else if (!skinBytes && effectiveSkinUrl) {
          setBootStatus(`Fetching ${effectiveSkinName || effectiveSkinUrl}...`);
          remoteBytesPromise = (async () => {
            const res = await fetch(effectiveSkinUrl);
            if (!res.ok) {
              throw new Error(
                `Failed to fetch skin (${res.status} ${res.statusText}): ${effectiveSkinUrl}`
              );
            }
            const buf = await res.arrayBuffer();
            const cleanPath = effectiveSkinUrl.split("?")[0].split("#")[0];
            const seg = cleanPath.substring(cleanPath.lastIndexOf("/") + 1);
            skinName = effectiveSkinName || decodeURIComponent(seg || "skin.wal");
            skinBytes = new Uint8Array(buf);
          })();
        }

        const [c] = await Promise.all([wasmPromise, remoteBytesPromise]);
        if (cancelled) return;

        setTemplates(c.getTemplates());

        let initialSummary: ProjectSummary;
        if (skinBytes && skinBytes.length > 0) {
          if (targetTemplate) setCurrentTemplate(targetTemplate);
          initialSummary = c.loadArchive(skinName || "skin.wal", skinBytes);
        } else if (targetTemplate) {
          setCurrentTemplate(targetTemplate);
          initialSummary = c.loadTemplate(targetTemplate);
        } else {
          initialSummary = c.summary();
        }

        // Apply handoff fileContent override (e.g. from Docs Classic Config Editor)
        if (fileContent && targetFile) {
          initialSummary = c.writeText(targetFile, fileContent, true);
        }

        if (cancelled) return;
        sourceKeyRef.current = resolvedSourceKey;
        setClient(c);
        setSummary(initialSummary);
        setPlayerState(c.playerState());
        refreshTreesFromClient(c, initialSummary);

        const defText = pickDefaultTextFile(initialSummary);
        const defImg = pickDefaultImageFile(initialSummary);
        const fileExists = (p?: string | null) =>
          !!p && initialSummary.files.some((f) => f.path.toLowerCase() === p.toLowerCase());
        const exactPath = (p: string) =>
          initialSummary.files.find((f) => f.path.toLowerCase() === p.toLowerCase())?.path || p;

        let initialCode =
          restoredEditorState?.activeCodeFile && fileExists(restoredEditorState.activeCodeFile)
            ? exactPath(restoredEditorState.activeCodeFile)
            : defText;
        let initialTabs =
          restoredEditorState?.openCodeTabs && restoredEditorState.openCodeTabs.length > 0
            ? restoredEditorState.openCodeTabs.filter((p) => fileExists(p)).map(exactPath)
            : initialCode
              ? [initialCode]
              : [];
        if (initialCode && !initialTabs.includes(initialCode)) {
          initialTabs = [...initialTabs, initialCode];
        }
        let initialPaint =
          restoredEditorState?.activePaintFile && fileExists(restoredEditorState.activePaintFile)
            ? exactPath(restoredEditorState.activePaintFile)
            : defImg;
        let initialCursor: string | null =
          restoredEditorState?.activeCursorFile && fileExists(restoredEditorState.activeCursorFile)
            ? exactPath(restoredEditorState.activeCursorFile)
            : null;
        const initialZoneId = restoredEditorState?.activePaintZoneId ?? null;
        const initialHideMain = restoredEditorState?.hideMain ?? false;

        setActiveCodeFile(initialCode);
        setOpenCodeTabs(initialTabs);
        setActivePaintFile(initialPaint);
        setActivePaintZoneId(initialZoneId);
        setActiveCursorFile(initialCursor);
        setHideMain(initialHideMain);

        if (targetFile) {
          const match = initialSummary.files.find(
            (f) => f.path.toLowerCase() === targetFile!.toLowerCase()
          );
          if (match) {
            if (match.kind === "image") {
              initialPaint = match.path;
              initialCursor = null;
              setActivePaintFile(match.path);
              setActiveCursorFile(null);
              if (!targetMode) targetMode = "paint";
            } else if (match.kind === "cursor") {
              initialCursor = match.path;
              setActiveCursorFile(match.path);
              if (!targetMode) targetMode = "paint";
            } else {
              initialCode = match.path;
              setActiveCodeFile(match.path);
              if (!initialTabs.includes(match.path)) {
                initialTabs = [...initialTabs, match.path];
              }
              setOpenCodeTabs(initialTabs);
              if (!targetMode) targetMode = "code";
            }
          }
        }
        const resolvedMode: StudioMode = targetMode || "stage";
        if (targetMode) setMode(targetMode);
        sessionReadyRef.current = true;

        // Immediately record fresh launches in IndexedDB with their sourceKey so a reload preserves edits
        if (!restoredFromSession) {
          hasEditsRef.current = !!(fileContent && targetFile);
          const initialActive =
            resolvedMode === "paint" ? initialCursor || initialPaint : initialCode || initialPaint;
          void flushSessionSave({
            client: c,
            summary: initialSummary,
            template: targetTemplate || "starter_2x",
            mode: resolvedMode,
            activeFile: initialActive,
            sourceKey: resolvedSourceKey,
            editorState: {
              openCodeTabs: initialTabs,
              activeCodeFile: initialCode,
              activePaintFile: initialPaint,
              activePaintZoneId: initialZoneId,
              activeCursorFile: initialCursor,
              hideMain: initialHideMain,
            },
          });
        }
      } catch (e) {
        if (!cancelled) {
          setBootError(String(e instanceof Error ? e.stack || e.message : e));
        }
      }
    }
    void boot();
    return () => {
      cancelled = true;
    };
  }, [refreshTreesFromClient, flushSessionSave]);

  // 60fps Live Runtime Animation Loop
  useEffect(() => {
    if (!client) return;
    let rafId = 0;
    let lastTs = performance.now();
    let lastUiSync = 0;

    const loop = (now: number) => {
      const dt = Math.min(60, Math.max(0, now - lastTs));
      lastTs = now;
      const changed = client.tick(dt);
      if (changed) {
        setFrameVersion((v) => v + 1);
      }
      if (now - lastUiSync > 250) {
        lastUiSync = now;
        setPlayerState(client.playerState());
      }
      rafId = requestAnimationFrame(loop);
    };
    rafId = requestAnimationFrame(loop);
    return () => cancelAnimationFrame(rafId);
  }, [client]);

  const applyProjectUndoRedo = useCallback(
    (dir: "undo" | "redo"): boolean => {
      if (!client || !summary) return false;
      if (dir === "undo" && !summary.can_undo_project) return false;
      if (dir === "redo" && !summary.can_redo_project) return false;
      try {
        const prevPaths = new Set(summary.files.map((f) => f.path));
        const res = dir === "undo" ? client.undoProject() : client.redoProject();
        const next = res.summary;
        syncProjectState(client, next, false);
        setProjectRev((r) => r + 1);
        setPreferProjectUndo(true);

        const nextPaths = new Set(next.files.map((f) => f.path));
        const addedFiles = next.files.filter((f) => !prevPaths.has(f.path));

        setOpenCodeTabs((prev) => prev.filter((p) => nextPaths.has(p)));

        const restoredImg = addedFiles.find((f) => f.kind === "image");
        const restoredCursor = addedFiles.find((f) => f.kind === "cursor");
        const restoredText = addedFiles.find(
          (f) => f.kind === "xml" || f.kind === "maki" || f.kind === "config" || f.kind === "text"
        );

        if (restoredImg) {
          setActiveCursorFile(null);
          setActivePaintFile(restoredImg.path);
        } else if (activePaintFile && !nextPaths.has(activePaintFile)) {
          setActivePaintFile(pickDefaultImageFile(next));
        }

        if (restoredCursor) {
          setActiveCursorFile(restoredCursor.path);
        } else if (activeCursorFile && !nextPaths.has(activeCursorFile)) {
          setActiveCursorFile(null);
        }

        if (restoredText) {
          setActiveCodeFile(restoredText.path);
          setOpenCodeTabs((prev) =>
            prev.includes(restoredText.path) ? prev : [...prev, restoredText.path]
          );
        } else if (activeCodeFile && !nextPaths.has(activeCodeFile)) {
          setActiveCodeFile(pickDefaultTextFile(next));
        }

        notify(`${dir === "undo" ? "Undid" : "Redid"}: ${res.label}`);
        return true;
      } catch (e) {
        notify(String(e));
        return false;
      }
    },
    [client, summary, activePaintFile, activeCursorFile, activeCodeFile, syncProjectState, notify]
  );

  // Global keyboard shortcuts (Cmd+K, Cmd+Z/Shift+Z, Alt+1..4, I/V on stage)
  useEffect(() => {
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "k") {
        e.preventDefault();
        setPaletteOpen((v) => !v);
        return;
      }
      const targetEl = e.target as HTMLElement | null;
      const inEditable =
        targetEl instanceof HTMLInputElement ||
        targetEl instanceof HTMLTextAreaElement ||
        !!targetEl?.isContentEditable ||
        !!targetEl?.closest?.(".cm-editor");
      if (!inEditable && (e.metaKey || e.ctrlKey)) {
        const k = e.key.toLowerCase();
        // PixelStudio handles its own coordinated Cmd+Z/Shift+Z when painting an image
        const pixelOwnsUndo = mode === "paint" && !activeCursorFile;
        if (!pixelOwnsUndo && (k === "z" || k === "y")) {
          const isRedo = k === "y" || e.shiftKey;
          if (applyProjectUndoRedo(isRedo ? "redo" : "undo")) {
            e.preventDefault();
            return;
          }
        }
      }
      if (e.altKey && !e.metaKey && !e.ctrlKey && !inEditable) {
        if (e.code === "Digit1" || e.key === "1") {
          e.preventDefault();
          setMode("stage");
        } else if (e.code === "Digit2" || e.key === "2") {
          e.preventDefault();
          setMode("paint");
        } else if (e.code === "Digit3" || e.key === "3") {
          e.preventDefault();
          setMode("code");
        } else if (e.code === "Digit4" || e.key === "4") {
          e.preventDefault();
          setMode("debug");
        }
      }
      if (
        mode === "stage" &&
        !e.metaKey &&
        !e.ctrlKey &&
        !e.altKey &&
        !inEditable
      ) {
        if (e.key.toLowerCase() === "v") setPickMode(true);
        else if (e.key.toLowerCase() === "i") setPickMode(false);
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [mode, activeCursorFile, applyProjectUndoRedo]);

  // Open any file in the right studio mode automatically
  const openFile = useCallback(
    (path: string, line?: number) => {
      if (!summary) return;
      const match =
        summary.files.find((f) => f.path.toLowerCase() === path.toLowerCase()) ||
        summary.files.find(
          (f) => f.path.split("/").pop()?.toLowerCase() === path.split("/").pop()?.toLowerCase()
        );
      const actualPath = match?.path || path;
      const lc = actualPath.toLowerCase();

      if (match?.kind === "image" || /\.(png|bmp|gif|jpe?g)$/i.test(lc)) {
        setActiveCursorFile(null);
        setActivePaintFile(actualPath);
        setActivePaintZoneId(null);
        setMode("paint");
      } else if (match?.kind === "cursor" || /\.(cur|ani|ico)$/i.test(lc)) {
        setActiveCursorFile(actualPath);
        setMode("paint");
      } else {
        setActiveCodeFile(actualPath);
        setOpenCodeTabs((prev) =>
          prev.includes(actualPath) ? prev : [...prev, actualPath]
        );
        setCodeJumpLine(line ?? null);
        setMode("code");
      }
      if (isMobile) {
        setLeftOpen(false);
        setRightOpen(false);
      }
    },
    [summary, isMobile]
  );

  const confirmIfEdited = useCallback(
    (
      title: string,
      description: string,
      confirmLabel: string,
      onConfirm: () => void | Promise<void>
    ) => {
      if (!hasEditsRef.current) {
        void onConfirm();
        return;
      }
      setConfirmRequest({
        title,
        description,
        confirmLabel,
        tone: "danger",
        showBackup: true,
        onConfirm,
      });
    },
    []
  );

  const loadTemplateWithConfirm = useCallback(
    (id: string) => {
      if (!client || !summary) return;
      const remoteTpl = findRemoteTemplate(id);
      const tplLabel =
        remoteTpl?.label || templates.find((t) => t.id === id)?.label || id;
      confirmIfEdited(
        `Replace "${summary.name}"?`,
        `Loading "${tplLabel}" will replace your current project and discard unsaved edits.`,
        "Replace Project",
        async () => {
          if (remoteTpl) {
            notify(`Fetching ${remoteTpl.name}...`);
            try {
              const res = await fetch(remoteTpl.url);
              if (!res.ok) {
                throw new Error(`HTTP ${res.status} ${res.statusText}`);
              }
              const buf = new Uint8Array(await res.arrayBuffer());
              hasEditsRef.current = false;
              sourceKeyRef.current = `template:${remoteTpl.id}`;
              clearLaunchQueryParams();
              setCurrentTemplate(remoteTpl.id);
              const next = client.loadArchive(remoteTpl.name, buf);
              syncProjectState(client, next, true);
              notify(`Loaded ${remoteTpl.name}`);
            } catch (e) {
              notify(`Failed to fetch ${remoteTpl.name}: ${String(e)}`);
            }
            return;
          }
          hasEditsRef.current = false;
          sourceKeyRef.current = `template:${id}`;
          clearLaunchQueryParams();
          setCurrentTemplate(id);
          const next = client.loadTemplate(id);
          syncProjectState(client, next, true);
          notify(`Loaded template "${id}"`);
        }
      );
    },
    [client, summary, templates, confirmIfEdited, syncProjectState, notify]
  );

  // Upload or drop files (archive OR individual assets)
  const handleFilesDropOrUpload = useCallback(
    async (files: FileList | File[]) => {
      if (!client || !summary) return;
      const arr = Array.from(files);
      if (arr.length === 0) return;

      // Single archive (.wsz / .wal / .zip) replaces project
      if (arr.length === 1 && /\.(wsz|wal|zip)$/i.test(arr[0].name)) {
        const archiveFile = arr[0];
        const buf = new Uint8Array(await archiveFile.arrayBuffer());
        confirmIfEdited(
          `Replace "${summary.name}"?`,
          `Opening "${archiveFile.name}" will replace your current project and discard unsaved edits.`,
          "Replace Project",
          () => {
            try {
              hasEditsRef.current = false;
              sourceKeyRef.current = `local:${archiveFile.name}`;
              clearLaunchQueryParams();
              const next = client.loadArchive(archiveFile.name, buf);
              syncProjectState(client, next, true);
              notify(`Loaded ${archiveFile.name}`);
            } catch (e) {
              notify(`Failed to load archive: ${String(e)}`);
            }
          }
        );
        return;
      }

      // Otherwise import as project assets
      let lastSummary = summary;
      let lastPath = "";
      for (const f of arr) {
        const buf = new Uint8Array(await f.arrayBuffer());
        lastSummary = client.writeBytes(f.name, buf, false);
        lastPath = f.name;
      }
      hasEditsRef.current = true;
      lastSummary = client.rebuild();
      syncProjectState(client, lastSummary, false);
      setPreferProjectUndo(true);
      if (lastPath) openFile(lastPath);
      notify(`Imported ${arr.length} file${arr.length > 1 ? "s" : ""}`);
    },
    [client, summary, confirmIfEdited, syncProjectState, openFile, notify]
  );

  const handleLoadRemoteUrl = useCallback(
    async (url: string, friendlyName?: string) => {
      if (!client || !summary) return;
      const res = await fetch(url);
      if (!res.ok) {
        throw new Error(`HTTP ${res.status} ${res.statusText} fetching ${url}`);
      }
      const buf = new Uint8Array(await res.arrayBuffer());
      const cleanPath = url.split("?")[0].split("#")[0];
      const seg = cleanPath.substring(cleanPath.lastIndexOf("/") + 1);
      const name = friendlyName || decodeURIComponent(seg || "skin.wal");
      const applyArchive = () => {
        hasEditsRef.current = false;
        sourceKeyRef.current = `url:${url}`;
        clearLaunchQueryParams();
        const next = client.loadArchive(name, buf);
        syncProjectState(client, next, true);
        notify(`Loaded ${name}`);
      };
      if (hasEditsRef.current) {
        setUrlModalOpen(false);
        setConfirmRequest({
          title: `Replace "${summary.name}"?`,
          description: `Opening "${name}" from URL will replace your current project and discard unsaved edits.`,
          confirmLabel: "Replace Project",
          tone: "danger",
          showBackup: true,
          onConfirm: applyArchive,
        });
      } else {
        applyArchive();
      }
    },
    [client, summary, syncProjectState, notify]
  );

  // Panel drag resizing helpers
  const startLeftResize = (e: React.MouseEvent) => {
    e.preventDefault();
    const startX = e.clientX;
    const orig = leftWidth;
    const onMove = (ev: MouseEvent) =>
      setLeftWidth(Math.max(180, Math.min(420, orig + (ev.clientX - startX))));
    const onUp = () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  };

  const startRightResize = (e: React.MouseEvent) => {
    e.preventDefault();
    const startX = e.clientX;
    const orig = rightWidth;
    const onMove = (ev: MouseEvent) =>
      setRightWidth(Math.max(240, Math.min(540, orig - (ev.clientX - startX))));
    const onUp = () => {
      window.removeEventListener("mousemove", onMove);
      window.removeEventListener("mouseup", onUp);
    };
    window.addEventListener("mousemove", onMove);
    window.addEventListener("mouseup", onUp);
  };

  if (!client || !summary || !playerState) {
    return (
      <div className="w-full h-full flex flex-col items-center justify-center bg-[#0e1117] text-slate-200 gap-4 p-6">
        <img
          src={`${import.meta.env.BASE_URL}favicon.svg`}
          alt=""
          width={56}
          height={56}
          className="rounded-xl shadow-lg"
          onError={(e) => {
            (e.currentTarget as HTMLImageElement).style.display = "none";
          }}
        />
        {!bootError ? (
          <>
            <Loader2 className="w-6 h-6 text-[#4ae3b5] animate-spin" />
            <div className="text-[18px] font-bold tracking-tight text-[#4ae3b5]">
              walkit-studio
            </div>
            <div className="text-[13px] text-slate-400">{bootStatus}</div>
          </>
        ) : (
          <div className="max-w-xl bg-rose-950/60 border border-rose-500/40 rounded-xl p-4 space-y-2">
            <div className="text-[14px] font-semibold text-rose-200">
              Failed to start walkit-studio
            </div>
            <pre className="text-[11.5px] font-mono-code text-rose-300 whitespace-pre-wrap overflow-x-auto">
              {bootError}
            </pre>
          </div>
        )}
      </div>
    );
  }

  const errCount = summary.validation.filter((v) => v.severity === "error").length;
  const warnCount = summary.validation.filter((v) => v.severity === "warn").length;

  const toggleContainer = (c: ContainerInfo) => {
    const next = c.visible ? client.closeWindow(c.id) : client.openWindow(c.id);
    syncProjectState(client, next, false);
  };

  const toggleShadeAll = () => {
    const shadeable = summary.windows.filter((w) =>
      w.layouts.some((l) => l.toLowerCase().includes("shade"))
    );
    const allShaded =
      shadeable.length > 0 &&
      shadeable.every((w) => w.layout.toLowerCase().includes("shade"));
    let latest = summary;
    for (const w of shadeable) {
      const target = allShaded
        ? w.layouts.find((l) => l.toLowerCase().includes("normal")) || w.layouts[0]
        : w.layouts.find((l) => l.toLowerCase().includes("shade"));
      if (target) {
        latest = client.setWindowLayout(w.id, target);
      }
    }
    syncProjectState(client, latest, false);
  };

  const activeExplorerFile =
    mode === "paint"
      ? activeCursorFile || activePaintFile
      : activeCodeFile;

  return (
    <div
      className="w-full h-full flex flex-col bg-[#0b0e13] text-slate-200 overflow-hidden"
      onDragOver={(e) => {
        e.preventDefault();
        if (!dragActive) setDragActive(true);
      }}
      onDragLeave={(e) => {
        if (e.currentTarget === e.target) setDragActive(false);
      }}
      onDrop={(e) => {
        e.preventDefault();
        setDragActive(false);
        if (e.dataTransfer.files && e.dataTransfer.files.length > 0) {
          void handleFilesDropOrUpload(e.dataTransfer.files);
        }
      }}
    >
      {/* Hidden local archive picker */}
      <input
        ref={archiveInputRef}
        type="file"
        accept=".wsz,.wal,.zip"
        className="hidden"
        onChange={(e) => {
          if (e.target.files && e.target.files.length > 0) {
            void handleFilesDropOrUpload(e.target.files);
            e.target.value = "";
          }
        }}
      />

      {/* Top Chrome Bar */}
      <TopBar
        summary={summary}
        mode={mode}
        onModeChange={setMode}
        templates={templates}
        onSelectTemplate={loadTemplateWithConfirm}
        onOpenArchiveFile={() => archiveInputRef.current?.click()}
        onOpenUrl={() => setUrlModalOpen(true)}
        onExport={() => {
          try {
            const bytes = client.exportArchive();
            downloadBytes(summary.export_filename, bytes);
            notify(`Exported ${summary.export_filename} (${(bytes.length / 1024).toFixed(1)} KB)`);
          } catch (e) {
            notify(`Export failed: ${String(e)}`);
          }
        }}
        onRebuild={() => {
          const next = client.rebuild();
          syncProjectState(client, next, false);
          notify(next.build_error ? "Build error - see Debug tab" : "Skin rebuilt cleanly");
        }}
        onRenameProject={(name) => {
          hasEditsRef.current = true;
          client.setProjectName(name);
          syncProjectState(client, client.summary(), false);
        }}
        onOpenCommandPalette={() => setPaletteOpen(true)}
        onOpenThemeEditor={() => { setMode("stage"); setThemeEditorOpen(true); }}
        onOpenDocs={() =>
          setDocsModal({
            open: true,
            tab: summary.is_classic ? "classic" : "xml",
            query: "",
            zoneId: "",
          })
        }
        playerState={playerState}
        onUpdatePlayer={(patch) => {
          const st = client.updatePlayerState(patch);
          setPlayerState(st);
          setFrameVersion((v) => v + 1);
        }}
        appActive={appActive}
        onToggleAppActive={() => {
          const next = !appActive;
          setAppActive(next);
          client.setAppActive(next);
          setFrameVersion((v) => v + 1);
        }}
      />

      {/* Compact dismissible mobile notice */}
      {isMobile && !mobileNoticeDismissed && (
        <div className="px-2.5 py-1 bg-amber-500/10 border-b border-amber-500/25 flex items-center gap-2 text-[11px] text-amber-200 shrink-0">
          <Smartphone className="w-3.5 h-3.5 text-amber-300 shrink-0" />
          <span className="flex-1 leading-tight">
            Mobile view: best on desktop. Tap <strong>Files</strong> or{" "}
            <strong>{mode === "stage" ? "Inspector" : "Preview"}</strong> below to open panels.
          </span>
          <button
            type="button"
            onClick={() => setMobileNoticeDismissed(true)}
            aria-label="Dismiss mobile notice"
            className="p-0.5 rounded hover:bg-amber-500/20 text-amber-300 shrink-0"
          >
            <X className="w-3.5 h-3.5" />
          </button>
        </div>
      )}

      {/* 3-Column Resizable Workbench (slide-over drawers on mobile) */}
      <div className="flex-1 flex min-h-0 overflow-hidden relative">
        {/* Tap-to-close backdrop for mobile slide-over drawers */}
        {isMobile && (leftOpen || rightOpen) && (
          <div
            onClick={() => {
              setLeftOpen(false);
              setRightOpen(false);
            }}
            className="absolute inset-0 z-20 bg-black/55 backdrop-blur-[1px]"
          />
        )}

        {/* Left Sidebar: Files & Layers */}
        {leftOpen && (
          <>
            <div
              style={isMobile ? undefined : { width: leftWidth }}
              className={
                isMobile
                  ? "absolute inset-y-0 left-0 z-30 w-[86vw] max-w-[320px] shadow-2xl overflow-hidden"
                  : "shrink-0 h-full overflow-hidden"
              }
            >
              <FileExplorer
                client={client}
                summary={summary}
                activeFile={activeExplorerFile}
                activeZoneId={activePaintZoneId}
                onOpenFile={openFile}
                onSelectSpriteZone={(path, zoneId, lockZone) => {
                  setActiveCursorFile(null);
                  setActivePaintFile(path);
                  setActivePaintZoneId(zoneId);
                  setActivePaintLockZone(!!lockZone);
                  setMode("paint");
                  if (isMobile) setLeftOpen(false);
                }}
                onCreateFile={(path) => {
                  try {
                    hasEditsRef.current = true;
                    const next = client.createFile(path);
                    syncProjectState(client, next, false);
                    setPreferProjectUndo(true);
                    openFile(path);
                    notify(`Created ${path}`);
                  } catch (e) {
                    notify(String(e));
                  }
                }}
                onRenameFile={(oldPath, newPath) => {
                  try {
                    hasEditsRef.current = true;
                    const next = client.renameFile(oldPath, newPath);
                    syncProjectState(client, next, false);
                    setPreferProjectUndo(true);
                    setProjectRev((r) => r + 1);
                    if (activeCodeFile === oldPath) setActiveCodeFile(newPath);
                    setOpenCodeTabs((prev) =>
                      prev.map((p) => (p === oldPath ? newPath : p))
                    );
                    if (activePaintFile === oldPath) setActivePaintFile(newPath);
                    notify(`Renamed to ${newPath}`);
                  } catch (e) {
                    notify(String(e));
                  }
                }}
                onDeleteFile={(path, includeHiDpi) => {
                  hasEditsRef.current = true;
                  const next = client.deleteFile(path, includeHiDpi);
                  syncProjectState(client, next, false);
                  setPreferProjectUndo(true);
                  setOpenCodeTabs((prev) => prev.filter((p) => p !== path));
                  if (activeCodeFile === path) setActiveCodeFile(pickDefaultTextFile(next));
                  if (activePaintFile === path) setActivePaintFile(pickDefaultImageFile(next));
                  if (activeCursorFile === path) setActiveCursorFile(null);
                  notify(`Deleted ${path}`);
                }}
                onUploadFiles={(fl) => void handleFilesDropOrUpload(fl)}
                onUndoProject={() => {
                  applyProjectUndoRedo("undo");
                }}
                onRedoProject={() => {
                  applyProjectUndoRedo("redo");
                }}
                onSearchText={(needle) => client.searchText(needle)}
                windows={summary.windows}
                windowTrees={windowTrees}
                selectedObj={
                  inspection
                    ? { windowId: inspection.window_id, objId: inspection.node.obj_id }
                    : null
                }
                hoveredObj={hoveredObj}
                onSelectLayer={(windowId, objId) => {
                  const detail = client.inspectObject(windowId, objId);
                  setInspection(detail);
                  if (mode !== "stage") setMode("stage");
                  if (isMobile) setLeftOpen(false);
                }}
                onHoverLayer={setHoveredObj}
              />
            </div>
            {!isMobile && (
              <div
                onMouseDown={startLeftResize}
                className="w-1 shrink-0 cursor-col-resize bg-transparent hover:bg-[#4ae3b5]/40 transition-colors"
                title="Drag to resize sidebar"
              />
            )}
          </>
        )}

        {/* Center Main Workspace */}
        <main className="flex-1 min-w-0 h-full overflow-hidden relative">
          {mode === "stage" && (
            <StageCanvas
              client={client}
              summary={summary}
              windows={summary.windows}
              windowTrees={windowTrees}
              densityScale={densityScale}
              onDensityChange={setDensityScale}
              pickMode={pickMode}
              onPickModeChange={setPickMode}
              showBounds={showBounds}
              onShowBoundsChange={setShowBounds}
              hideMain={hideMain}
              onToggleHideMain={() => setHideMain((v) => !v)}
              selectedObj={
                inspection
                  ? { windowId: inspection.window_id, objId: inspection.node.obj_id }
                  : null
              }
              hoveredObj={hoveredObj}
              highlightDrawRect={highlightDrawRect}
              onSelectObject={setInspection}
              onHoverObject={setHoveredObj}
              onToggleContainer={toggleContainer}
              onSetWindowLayout={(wid, layout) => {
                const next = client.setWindowLayout(wid, layout);
                syncProjectState(client, next, false);
              }}
              onToggleShadeAll={toggleShadeAll}
              onPaintAsset={(file, zoneId) => {
                setActiveCursorFile(null);
                setActivePaintFile(file);
                setActivePaintZoneId(zoneId ?? null);
                setInspection(null);
                setHoveredObj(null);
                setPickMode(false);
                setMode("paint");
              }}
              onJumpToCode={(file, line) => openFile(file, line)}
              onOpenDocsTarget={(kind, target, zoneId) =>
                setDocsModal({ open: true, tab: kind, query: target, zoneId: zoneId || "" })
              }
              onNotify={notify}
              frameVersion={frameVersion}
            />
          )}

          {mode === "paint" &&
            (activeCursorFile ? (
              <CursorStudio
                client={client}
                summary={summary}
                activePath={activeCursorFile}
                onSummaryChange={(next) => {
                  hasEditsRef.current = true;
                  syncProjectState(client, next, false);
                }}
                onNotify={notify}
              />
            ) : (
              <PixelStudio
                client={client}
                summary={summary}
                activePath={activePaintFile}
                projectRev={projectRev}
                preferProjectUndo={preferProjectUndo}
                initialZoneId={activePaintZoneId}
                initialLockZone={activePaintLockZone}
                onActiveZoneChange={(zid) => setActivePaintZoneId(zid)}
                onSelectImagePath={(p) => {
                  setActiveCursorFile(null);
                  setActivePaintFile(p);
                  setActivePaintZoneId(null);
                  setActivePaintLockZone(false);
                }}
                onSummaryChange={(next) => {
                  hasEditsRef.current = true;
                  syncProjectState(client, next, false);
                  if (next.undo_project_label !== summary.undo_project_label) {
                    setPreferProjectUndo(true);
                  }
                }}
                onLivePixelMutated={() => {
                  hasEditsRef.current = true;
                  setPreferProjectUndo(false);
                  setFrameVersion((v) => v + 1);
                  scheduleSessionSave(400);
                }}
                onProjectUndo={() => applyProjectUndoRedo("undo")}
                onProjectRedo={() => applyProjectUndoRedo("redo")}
                onOpenDocsTarget={(kind, target, zoneId) =>
                  setDocsModal({ open: true, tab: kind, query: target, zoneId: zoneId || "" })
                }
                onNotify={notify}
              />
            ))}

          {mode === "code" && (
            <CodeStudio
              client={client}
              summary={summary}
              openTabs={openCodeTabs}
              activePath={activeCodeFile}
              projectRev={projectRev}
              jumpLine={codeJumpLine}
              onSelectTab={(p) => {
                setActiveCodeFile(p);
                setCodeJumpLine(null);
              }}
              onCloseTab={(p) => {
                setOpenCodeTabs((prev) => {
                  const next = prev.filter((x) => x !== p);
                  if (activeCodeFile === p) setActiveCodeFile(next[next.length - 1] || "");
                  return next;
                });
              }}
              onOpenFile={openFile}
              onSummaryChange={(next) => {
                hasEditsRef.current = true;
                syncProjectState(client, next, false);
              }}
              onTextMutated={() => {
                hasEditsRef.current = true;
                scheduleSessionSave(350);
              }}
              onOpenDocsTarget={(kind, target, zoneId) =>
                setDocsModal({ open: true, tab: kind, query: target, zoneId: zoneId || "" })
              }
              onNotify={notify}
            />
          )}

          {mode === "debug" && (
            <DebugStudio
              client={client}
              summary={summary}
              windows={summary.windows}
              onHoverDrawRect={setHighlightDrawRect}
              onReplayLimitChange={setReplayLimit}
              onOpenFile={openFile}
              onPaintAsset={(file, zoneId) => {
                setActiveCursorFile(null);
                setActivePaintFile(file);
                setActivePaintZoneId(zoneId ?? null);
                setActivePaintLockZone(false);
                setInspection(null);
                setHoveredObj(null);
                setPickMode(false);
                setMode("paint");
              }}
              onInspectObject={(windowId, objId) => {
                const detail = client.inspectObject(windowId, objId);
                setInspection(detail);
                setMode("stage");
              }}
              onNotify={notify}
              frameVersion={frameVersion}
            />
          )}
        </main>

        {/* Right Sidebar: Inspector (in Stage) OR Docked Live Preview (in Paint/Code/Debug) */}
        {rightOpen && (
          <>
            {!isMobile && (
              <div
                onMouseDown={startRightResize}
                className="w-1 shrink-0 cursor-col-resize bg-transparent hover:bg-[#4ae3b5]/40 transition-colors"
                title="Drag to resize right panel"
              />
            )}
            <div
              style={isMobile ? undefined : { width: rightWidth }}
              className={
                isMobile
                  ? "absolute inset-y-0 right-0 z-30 w-[88vw] max-w-[340px] shadow-2xl overflow-hidden"
                  : "shrink-0 h-full overflow-hidden"
              }
            >
              {mode === "stage" ? (
                <InspectorPanel
                  summary={summary}
                  inspection={inspection}
                  onPaintAsset={(file, zoneId) => {
                    setActiveCursorFile(null);
                    setActivePaintFile(file);
                    setActivePaintZoneId(zoneId ?? null);
                    setInspection(null);
                    setHoveredObj(null);
                    setPickMode(false);
                    setMode("paint");
                    if (isMobile) setRightOpen(false);
                  }}
                  onJumpToCode={(file, line) => openFile(file, line)}
                  onLiveSetParam={(objId, key, value) => {
                    if (client.inspectSetParam(objId, key, value)) {
                      const nextSummary = client.summary();
                      refreshTreesFromClient(client, nextSummary);
                      setFrameVersion((v) => v + 1);
                      if (inspection) {
                        setInspection(client.inspectObject(inspection.window_id, objId));
                      }
                      notify(`Live updated ${key}="${value}"`);
                    }
                  }}
                  onSelectColorTheme={(t) => {
                    const next = client.selectColorTheme(t);
                    syncProjectState(client, next, false);
                  }}
                  onOpenThemeEditor={() => { setMode("stage"); setThemeEditorOpen(true); }}
                  onOpenDocsTarget={(kind, target, zoneId) =>
                    setDocsModal({ open: true, tab: kind, query: target, zoneId: zoneId || "" })
                  }
                  onEnablePickMode={() => setPickMode(true)}
                  onClearSelection={() => setInspection(null)}
                  onNotify={notify}
                />
              ) : (
                <div className="h-full border-l border-[#222938]">
                  <StageCanvas
                    compact
                    client={client}
                    summary={summary}
                    windows={summary.windows}
                    windowTrees={windowTrees}
                    densityScale={densityScale}
                    onDensityChange={setDensityScale}
                    pickMode={pickMode}
                    onPickModeChange={setPickMode}
                    showBounds={showBounds}
                    onShowBoundsChange={setShowBounds}
                    hideMain={hideMain}
                    onToggleHideMain={() => setHideMain((v) => !v)}
                    selectedObj={
                      inspection
                        ? { windowId: inspection.window_id, objId: inspection.node.obj_id }
                        : null
                    }
                    hoveredObj={hoveredObj}
                    highlightDrawRect={highlightDrawRect}
                    replayLimit={replayLimit}
                    onSelectObject={(insp) => {
                      if (insp && mode === "paint") {
                        const targetFile =
                          insp.classic_sheet || insp.bitmaps[0]?.file;
                        const zoneId =
                          insp.classic_zone_id || insp.bitmaps[0]?.id;
                        if (targetFile) {
                          setActiveCursorFile(null);
                          setActivePaintFile(targetFile);
                          setActivePaintZoneId(zoneId ?? null);
                          setInspection(null);
                          setHoveredObj(null);
                          setPickMode(false);
                          return;
                        }
                      }
                      setInspection(insp);
                      if (insp && mode === "code" && insp.xml_file) {
                        openFile(insp.xml_file, insp.xml_line ?? undefined);
                      }
                    }}
                    onHoverObject={setHoveredObj}
                    onToggleContainer={toggleContainer}
                    onSetWindowLayout={(wid, layout) => {
                      const next = client.setWindowLayout(wid, layout);
                      syncProjectState(client, next, false);
                    }}
                    onToggleShadeAll={toggleShadeAll}
                    onPaintAsset={(file, zoneId) => {
                      setActiveCursorFile(null);
                      setActivePaintFile(file);
                      setActivePaintZoneId(zoneId ?? null);
                      setInspection(null);
                      setHoveredObj(null);
                      setPickMode(false);
                      setMode("paint");
                    }}
                    onJumpToCode={(file, line) => openFile(file, line)}
                    onOpenDocsTarget={(kind, target, zoneId) =>
                      setDocsModal({ open: true, tab: kind, query: target, zoneId: zoneId || "" })
                    }
                    onNotify={notify}
                    frameVersion={frameVersion}
                  />
                </div>
              )}
            </div>
          </>
        )}
      </div>

      {/* Bottom Status Bar */}
      <footer className="h-8 sm:h-6 px-2.5 bg-[#10141c] border-t border-[#222938] flex items-center gap-2.5 sm:gap-3 text-[11px] text-slate-400 select-none shrink-0">
        <button
          type="button"
          onClick={() => {
            setLeftOpen((v) => {
              const next = !v;
              if (next && isMobile) setRightOpen(false);
              return next;
            });
          }}
          title={leftOpen ? "Collapse Files & Layers panel" : "Show Files & Layers panel"}
          className={`flex items-center gap-1 hover:text-white ${leftOpen ? "text-[#5ce0b8]" : ""}`}
        >
          <PanelLeft className="w-3.5 h-3.5" />
          <span>Files</span>
        </button>

        <span className="font-mono-code text-slate-500 hidden sm:inline">
          {summary.file_count} files · {summary.script_count} scripts
        </span>

        {/* Validation Pill */}
        <button
          type="button"
          onClick={() => setMode("debug")}
          className={`flex items-center gap-1 px-1.5 py-0 rounded transition-colors ${
            errCount > 0 || summary.build_error
              ? "text-rose-300 hover:bg-rose-500/15"
              : warnCount > 0
                ? "text-amber-300 hover:bg-amber-500/15"
                : "text-teal-300 hover:bg-teal-500/15"
          }`}
          title="Open skin validator & debugger"
        >
          {errCount > 0 || summary.build_error ? (
            <AlertTriangle className="w-3 h-3" />
          ) : warnCount > 0 ? (
            <AlertTriangle className="w-3 h-3" />
          ) : (
            <CheckCircle2 className="w-3 h-3" />
          )}
          <span>
            {summary.build_error
              ? "Build error"
              : errCount > 0
                ? `${errCount} errors`
                : warnCount > 0
                  ? `${warnCount} warnings`
                  : "Valid skin"}
          </span>
        </button>

        <div className="ml-auto flex items-center gap-3">
          <span className="text-slate-500 hidden md:inline">
            {saveLabel}
          </span>
          <button
            type="button"
            onClick={() => {
              setConfirmRequest({
                title: "Reset Studio Session?",
                description: `This will permanently discard "${summary.name}" and clear your auto-saved browser session, returning to the default starter template.`,
                confirmLabel: "Reset & Discard",
                tone: "danger",
                showBackup: true,
                onConfirm: async () => {
                  await clearSession();
                  hasEditsRef.current = false;
                  sourceKeyRef.current = "default";
                  clearLaunchQueryParams();
                  setCurrentTemplate("starter_2x");
                  const next = client.loadTemplate("starter_2x");
                  syncProjectState(client, next, true);
                  notify("Cleared saved session and loaded starter template");
                },
              });
            }}
            title="Reset project and clear saved session (cannot be undone)"
            className="flex items-center gap-1 text-slate-500 hover:text-rose-300 transition-colors"
          >
            <RotateCcw className="w-3 h-3" />
            <span className="hidden sm:inline">Reset</span>
          </button>

          <button
            type="button"
            onClick={() => {
              setRightOpen((v) => {
                const next = !v;
                if (next && isMobile) setLeftOpen(false);
                return next;
              });
            }}
            title={
              rightOpen
                ? mode === "stage"
                  ? "Collapse Inspector panel"
                  : "Collapse Live Preview panel"
                : mode === "stage"
                  ? "Show Inspector panel"
                  : "Show Live Preview panel"
            }
            className={`flex items-center gap-1 hover:text-white ${rightOpen ? "text-[#5ce0b8]" : ""}`}
          >
            <span>
              {mode === "stage" ? "Inspector" : "Preview"}
            </span>
            <PanelRight className="w-3.5 h-3.5" />
          </button>
        </div>
      </footer>

      {/* Drag & Drop Full-Window Overlay */}
      {dragActive && (
        <div className="fixed inset-0 z-50 bg-[#0b0e14]/85 backdrop-blur-sm flex items-center justify-center pointer-events-none">
          <div className="border-2 border-dashed border-[#4ae3b5] bg-[#131a24] rounded-2xl px-10 py-8 text-center space-y-2 shadow-2xl">
            <Upload className="w-10 h-10 text-[#4ae3b5] mx-auto" />
            <div className="text-[16px] font-semibold text-white">
              Drop a .wsz / .wal skin or asset files
            </div>
            <p className="text-[12.5px] text-slate-400">
              Archives open as a new project; PNG, BMP, CUR, ANI, XML, and MAKI files import into
              this skin.
            </p>
          </div>
        </div>
      )}

      {/* Toast Notification */}
      {toast && (
        <div className="fixed bottom-9 right-4 z-50 bg-[#142322] border border-[#348573] text-[#e6fff7] px-3.5 py-2 rounded-lg shadow-2xl text-[12.5px] font-medium">
          {toast}
        </div>
      )}

      {/* Modals */}
      <CommandPalette
        open={paletteOpen}
        onClose={() => setPaletteOpen(false)}
        summary={summary}
        templates={templates}
        onOpenFile={openFile}
        onSelectTemplate={loadTemplateWithConfirm}
        onModeChange={setMode}
        onExport={() => {
          const bytes = client.exportArchive();
          downloadBytes(summary.export_filename, bytes);
          notify(`Exported ${summary.export_filename}`);
        }}
        onOpenThemeEditor={() => { setMode("stage"); setThemeEditorOpen(true); }}
        onOpenDocs={() =>
          setDocsModal({
            open: true,
            tab: summary.is_classic ? "classic" : "xml",
            query: "",
            zoneId: "",
          })
        }
      />

      <ThemeEditorModal
        open={themeEditorOpen}
        onClose={() => setThemeEditorOpen(false)}
        client={client}
        onSummaryChange={(next) => {
          hasEditsRef.current = true;
          syncProjectState(client, next, false);
          setProjectRev((r) => r + 1);
          setPreferProjectUndo(true);
        }}
        onLivePreviewTick={() => setFrameVersion((v) => v + 1)}
        onJumpToCode={(file, line) => {
          setThemeEditorOpen(false);
          openFile(file, line);
        }}
        onNotify={notify}
      />

      <DocsModal
        open={docsModal.open}
        onClose={() => setDocsModal((prev) => ({ ...prev, open: false }))}
        docs={client.getDocs()}
        initialTab={docsModal.tab}
        initialQuery={docsModal.query}
        initialZoneId={docsModal.zoneId}
      />

      <OpenUrlModal
        open={urlModalOpen}
        onClose={() => setUrlModalOpen(false)}
        onLoadUrl={handleLoadRemoteUrl}
      />

      <ConfirmDialog
        request={confirmRequest}
        exportFilename={summary.export_filename}
        onExportBackup={() => {
          try {
            const bytes = client.exportArchive();
            downloadBytes(summary.export_filename, bytes);
            notify(`Exported backup ${summary.export_filename}`);
          } catch (e) {
            notify(`Backup export failed: ${String(e)}`);
          }
        }}
        onCancel={() => setConfirmRequest(null)}
      />
    </div>
  );
};
