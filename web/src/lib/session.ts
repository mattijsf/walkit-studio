// SPDX-License-Identifier: GPL-3.0-or-later

import type { LaunchOptions, StageBackdrop, StudioMode } from "../types/studio";

const DB_NAME = "walkit_studio_db";
const STORE_NAME = "sessions";
const SESSION_KEY = "current";
const UI_PREFS_KEY = "walkit_studio_ui_prefs_v1";

export interface SessionEditorState {
  openCodeTabs?: string[];
  activeCodeFile?: string;
  activePaintFile?: string;
  activePaintZoneId?: string | null;
  activeCursorFile?: string | null;
  hideMain?: boolean;
}

export interface SavedSession {
  name: string;
  template: string;
  mode: string;
  activeFile: string;
  zipBytes: Uint8Array;
  savedAt: number;
  sourceKey?: string;
  editorState?: SessionEditorState;
  hasEdits?: boolean;
}

export interface StudioUiPrefs {
  densityScale?: 1 | 2;
  pickMode?: boolean;
  showBounds?: boolean;
  leftOpen?: boolean;
  rightOpen?: boolean;
  leftWidth?: number;
  rightWidth?: number;
  mobileNoticeDismissed?: boolean;
  stageBackdrop?: StageBackdrop;
  stageZoom?: number;
  stageCompactZoom?: number;
  paintTool?: string;
  paintBrushSize?: number;
  paintColorHex?: string;
  paintColorAlpha?: number;
  paintRecentColors?: string[];
  paintShowGrid?: boolean;
  paintZoneOverlay?: string;
  paintLockToZone?: boolean;
  paintSymH?: boolean;
  paintSymV?: boolean;
  explorerTab?: "files" | "layers";
  explorerSearchMode?: "name" | "content";
  codeMakiView?: "decompiled" | "bytecode";
  debugTab?: "draw" | "validate" | "maki" | "console";
  debugMakiView?: "decompiled" | "bytecode";
}

export function loadUiPrefs(): StudioUiPrefs {
  try {
    const raw = localStorage.getItem(UI_PREFS_KEY);
    if (!raw) return {};
    const parsed = JSON.parse(raw);
    return parsed && typeof parsed === "object" ? (parsed as StudioUiPrefs) : {};
  } catch {
    return {};
  }
}

export function patchUiPrefs(patch: Partial<StudioUiPrefs>): void {
  try {
    const prev = loadUiPrefs();
    localStorage.setItem(UI_PREFS_KEY, JSON.stringify({ ...prev, ...patch }));
  } catch {
    // Ignore storage quota / privacy mode errors
  }
}

function openSessionDb(): Promise<IDBDatabase | null> {
  return new Promise((resolve, reject) => {
    if (!("indexedDB" in window)) {
      resolve(null);
      return;
    }
    const req = indexedDB.open(DB_NAME, 1);
    req.onupgradeneeded = () => {
      const db = req.result;
      if (!db.objectStoreNames.contains(STORE_NAME)) {
        db.createObjectStore(STORE_NAME);
      }
    };
    req.onsuccess = () => resolve(req.result);
    req.onerror = () => reject(req.error);
  });
}

export async function saveSession(
  name: string,
  template: string,
  mode: StudioMode,
  activeFile: string,
  zipBytes: Uint8Array,
  sourceKey?: string,
  editorState?: SessionEditorState,
  hasEdits?: boolean
): Promise<void> {
  try {
    const db = await openSessionDb();
    if (!db) return;
    const copy = new Uint8Array(zipBytes);
    await new Promise<void>((resolve, reject) => {
      const tx = db.transaction(STORE_NAME, "readwrite");
      tx.objectStore(STORE_NAME).put(
        {
          name: name || "skin.wal",
          template: template || "",
          mode,
          activeFile: activeFile || "",
          zipBytes: copy,
          savedAt: Date.now(),
          sourceKey: sourceKey || "",
          editorState,
          hasEdits: !!hasEdits,
        },
        SESSION_KEY
      );
      tx.oncomplete = () => resolve();
      tx.onerror = () => reject(tx.error);
    });
  } catch (e) {
    console.warn("walkit-studio session save skipped:", e);
  }
}

export async function loadSession(): Promise<SavedSession | null> {
  try {
    const db = await openSessionDb();
    if (!db) return null;
    return await new Promise<SavedSession | null>((resolve, reject) => {
      const tx = db.transaction(STORE_NAME, "readonly");
      const req = tx.objectStore(STORE_NAME).get(SESSION_KEY);
      req.onsuccess = () => resolve((req.result as SavedSession) || null);
      req.onerror = () => reject(req.error);
    });
  } catch (e) {
    console.warn("walkit-studio session load skipped:", e);
    return null;
  }
}

export async function clearSession(): Promise<void> {
  try {
    const db = await openSessionDb();
    if (!db) return;
    await new Promise<void>((resolve, reject) => {
      const tx = db.transaction(STORE_NAME, "readwrite");
      tx.objectStore(STORE_NAME).delete(SESSION_KEY);
      tx.oncomplete = () => resolve();
      tx.onerror = () => reject(tx.error);
    });
  } catch (e) {
    console.warn("walkit-studio session clear skipped:", e);
  }
}

export function normalizeMode(raw?: string | null): StudioMode | undefined {
  if (!raw) return undefined;
  const lc = raw.toLowerCase().trim();
  if (lc === "inspect" || lc === "stage" || lc === "preview") return "stage";
  if (lc === "paint" || lc === "pixel" || lc === "sprites") return "paint";
  if (lc === "code" || lc === "xml" || lc === "maki") return "code";
  if (lc === "debug" || lc === "draw" || lc === "validate") return "debug";
  return undefined;
}

export function parseLaunchOptions(): LaunchOptions {
  const params = new URLSearchParams(window.location.search);
  return {
    template: params.get("template") || undefined,
    mode: normalizeMode(params.get("mode")),
    file: params.get("file") || undefined,
    skinUrl: params.get("url") || params.get("skin") || undefined,
    explicitName: params.get("name")?.trim() || undefined,
    handoffKey: params.get("handoff") || undefined,
    resetSession: params.get("reset") === "1",
  };
}

export function clearLaunchQueryParams(onlyKeys?: string[]): void {
  try {
    const url = new URL(window.location.href);
    const keys = onlyKeys ?? [
      "url",
      "skin",
      "template",
      "handoff",
      "reset",
      "file",
      "mode",
      "name",
    ];
    let changed = false;
    for (const k of keys) {
      if (url.searchParams.has(k)) {
        url.searchParams.delete(k);
        changed = true;
      }
    }
    if (changed) {
      const nextSearch = url.searchParams.toString();
      const nextUrl = `${url.pathname}${nextSearch ? `?${nextSearch}` : ""}${url.hash}`;
      window.history.replaceState(null, "", nextUrl);
    }
  } catch {
    // Ignore history restrictions in sandboxed iframes
  }
}

export interface HandoffPayload {
  name?: string;
  template?: string;
  mode?: StudioMode;
  file?: string;
  fileContent?: string;
  bytes?: Uint8Array;
}

export function readHandoff(key: string): HandoffPayload | null {
  try {
    const raw = localStorage.getItem("walkit_studio_handoff_" + key);
    if (!raw) return null;
    const parsed = JSON.parse(raw);
    if (!parsed || typeof parsed !== "object") return null;
    let bytes: Uint8Array | undefined;
    if (typeof parsed.b64 === "string") {
      const bin = atob(parsed.b64);
      bytes = new Uint8Array(bin.length);
      for (let i = 0; i < bin.length; i++) bytes[i] = bin.charCodeAt(i);
    }
    return {
      name: typeof parsed.name === "string" ? parsed.name : undefined,
      template: typeof parsed.template === "string" ? parsed.template : undefined,
      mode: normalizeMode(parsed.mode),
      file: typeof parsed.file === "string" ? parsed.file : undefined,
      fileContent: typeof parsed.fileContent === "string" ? parsed.fileContent : undefined,
      bytes,
    };
  } catch (e) {
    console.warn("walkit-studio handoff read failed:", e);
    return null;
  }
}

export function downloadBytes(filename: string, bytes: Uint8Array): void {
  const copy = new Uint8Array(bytes.byteLength);
  copy.set(bytes);
  const blob = new Blob([copy.buffer], { type: "application/octet-stream" });
  const url = URL.createObjectURL(blob);
  const a = document.createElement("a");
  a.href = url;
  a.download = filename;
  document.body.appendChild(a);
  a.click();
  a.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}

export const IS_MAC =
  typeof navigator !== "undefined" &&
  /Mac|iPhone|iPad|iPod/i.test(navigator.platform || navigator.userAgent);

export const ALT_KEY = IS_MAC ? "⌥" : "Alt";
export const ALT_KEY_NAME = IS_MAC ? "Option (⌥)" : "Alt";
export const MOD_KEY = IS_MAC ? "⌘" : "Ctrl";

export async function copyToClipboard(text: string): Promise<boolean> {
  if (!text) return false;
  try {
    if (navigator.clipboard && navigator.clipboard.writeText) {
      await navigator.clipboard.writeText(text);
      return true;
    }
  } catch {
    // Fallback below for HTTP LAN origins
  }
  try {
    const ta = document.createElement("textarea");
    ta.value = text;
    ta.setAttribute("readonly", "");
    ta.style.position = "fixed";
    ta.style.top = "-9999px";
    ta.style.opacity = "0";
    document.body.appendChild(ta);
    ta.focus();
    ta.select();
    const ok = document.execCommand("copy");
    ta.remove();
    return ok;
  } catch {
    return false;
  }
}
