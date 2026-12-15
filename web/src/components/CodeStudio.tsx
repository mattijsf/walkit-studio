// SPDX-License-Identifier: GPL-3.0-or-later

import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import { Compartment, EditorState, Prec, StateEffect, StateField } from "@codemirror/state";
import {
  Decoration,
  type DecorationSet,
  EditorView,
  GutterMarker,
  ViewPlugin,
  type ViewUpdate,
  drawSelection,
  dropCursor,
  gutter,
  highlightActiveLine,
  highlightActiveLineGutter,
  hoverTooltip,
  keymap,
  lineNumbers,
  rectangularSelection,
} from "@codemirror/view";
import { defaultKeymap, history, historyKeymap, indentWithTab } from "@codemirror/commands";
import {
  HighlightStyle,
  bracketMatching,
  foldGutter,
  foldKeymap,
  indentOnInput,
  indentUnit,
  syntaxHighlighting,
} from "@codemirror/language";
import {
  autocompletion,
  closeBrackets,
  closeBracketsKeymap,
  completionKeymap,
  startCompletion,
  type CompletionContext,
} from "@codemirror/autocomplete";
import { highlightSelectionMatches, searchKeymap } from "@codemirror/search";
import { xml } from "@codemirror/lang-xml";
import { cpp } from "@codemirror/lang-cpp";
import { tags as t } from "@lezer/highlight";
import { AlertCircle, BookOpen, Code2, Cpu, FilePlus2, Lock, Play, Sparkles, X } from "lucide-react";

import { MOD_KEY, loadUiPrefs, patchUiPrefs } from "../lib/session";
import type { StudioClient } from "../lib/engine";
import type { ProjectSummary } from "../types/studio";

interface CodeStudioProps {
  client: StudioClient;
  summary: ProjectSummary;
  openTabs: string[];
  activePath: string;
  projectRev?: number;
  jumpLine: number | null;
  onSelectTab: (path: string) => void;
  onCloseTab: (path: string) => void;
  onOpenFile: (path: string, line?: number) => void;
  onSummaryChange: (summary: ProjectSummary) => void;
  onTextMutated?: (path: string) => void;
  onOpenDocsTarget: (kind: "xml" | "classic" | "maki", target: string, zoneId?: string) => void;
  onNotify: (msg: string) => void;
}

const WINAMP_CLASSIC_VISCOLOR = `0,0,0 // 0: background
24,33,41 // 1: grid dots
239,49,16 // 2: spectrum top
240,75,14
241,102,12
242,128,10
243,155,7
244,181,5
245,207,3
246,234,1 // 9: spectrum mid
232,239,1
202,224,2
173,208,3
143,193,4
114,177,5
84,162,6
55,146,7
26,131,8 // 17: spectrum bottom
44,184,116 // 18: osc 1
60,204,136 // 19: osc 2
82,224,158 // 20: osc 3
118,238,184 // 21: osc 4
168,248,214 // 22: osc 5
232,232,232 // 23: peak dots`;

const WALKIT_MINT_VISCOLOR = `10,14,20 // 0: background
24,33,44 // 1: grid dots
251,191,36 // 2: spectrum top
245,204,64
226,218,92
194,228,122
156,234,150
120,234,172
92,228,184
74,227,181 // 9: spectrum mid
64,214,176
55,198,168
48,182,158
42,164,148
36,146,136
31,128,124
26,110,112
22,94,100 // 17: spectrum bottom
74,227,181 // 18: osc 1
96,236,198 // 19: osc 2
128,242,212 // 20: osc 3
166,248,228 // 21: osc 4
206,252,242 // 22: osc 5
251,191,36 // 23: peak dots`;

const studioTheme = EditorView.theme(
  {
    "&": {
      height: "100%",
      width: "100%",
      backgroundColor: "#0c0f15",
      color: "#dce4ee",
      fontSize: "13px",
      fontFamily:
        'ui-monospace, SFMono-Regular, Menlo, Monaco, Consolas, "Liberation Mono", monospace',
    },
    ".cm-scroller": {
      overflow: "auto",
      lineHeight: "1.56",
    },
    ".cm-content": {
      caretColor: "#4ae3b5",
      padding: "8px 0 36px 0",
    },
    ".cm-cursor, .cm-dropCursor": {
      borderLeftColor: "#4ae3b5",
      borderLeftWidth: "2px",
    },
    "&.cm-focused > .cm-scroller > .cm-selectionLayer .cm-selectionBackground, .cm-selectionBackground, .cm-content ::selection":
      {
        backgroundColor: "rgba(36, 102, 88, 0.55)",
      },
    ".cm-activeLine": {
      backgroundColor: "rgba(38, 48, 66, 0.34)",
    },
    ".cm-gutters": {
      backgroundColor: "#10141c",
      color: "#526074",
      borderRight: "1px solid #202736",
      userSelect: "none",
    },
    ".cm-activeLineGutter": {
      backgroundColor: "#181f2c",
      color: "#94a3b8",
    },
    ".cm-foldGutter .cm-gutterElement": {
      padding: "0 4px",
      color: "#64748b",
      cursor: "pointer",
    },
    ".cm-foldGutter .cm-gutterElement:hover": {
      color: "#4ae3b5",
    },
    ".cm-matchingBracket": {
      backgroundColor: "rgba(74, 227, 181, 0.2)",
      outline: "1px solid rgba(74, 227, 181, 0.6)",
      borderRadius: "2px",
    },
    ".cm-panels": {
      backgroundColor: "#141923",
      color: "#dce4ee",
      borderColor: "#263044",
    },
    ".cm-textfield": {
      backgroundColor: "#0b0e14",
      color: "#e2e8f0",
      border: "1px solid #303b52",
      borderRadius: "4px",
      padding: "2px 6px",
      outline: "none",
    },
    ".cm-button": {
      backgroundImage: "none",
      backgroundColor: "#1c2332",
      color: "#dce4ee",
      border: "1px solid #2f3a4f",
      borderRadius: "4px",
      padding: "2px 8px",
      cursor: "pointer",
    },
    ".cm-tooltip": {
      backgroundColor: "#131924",
      border: "1px solid #2e3b52",
      borderRadius: "8px",
      boxShadow: "0 12px 32px rgba(0,0,0,0.55)",
      color: "#dce4ee",
      fontSize: "12px",
    },
    ".cm-tooltip-autocomplete": {
      minWidth: "280px",
      maxWidth: "540px",
    },
    ".cm-tooltip-autocomplete > ul > li": {
      padding: "4px 9px",
      display: "flex",
      alignItems: "center",
      gap: "8px",
    },
    ".cm-tooltip-autocomplete > ul > li[aria-selected]": {
      backgroundColor: "#19443c",
      color: "#f8fafc",
    },
    ".cm-completionLabel": {
      color: "#e2e8f0",
      fontWeight: "600",
    },
    ".cm-completionDetail": {
      color: "#93c5fd",
      fontSize: "11px",
      fontStyle: "normal",
      marginLeft: "auto",
    },
    ".cm-completionInfo": {
      backgroundColor: "#10151f",
      borderLeft: "1px solid #263145",
      color: "#cbd5e1",
      padding: "8px 10px",
      fontSize: "11.5px",
      lineHeight: "1.45",
      maxWidth: "320px",
      fontFamily: '-apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif',
    },
    ".walkit-cm-color-gutter": {
      width: "20px",
      minWidth: "20px",
    },
    ".walkit-cm-color-gutter .cm-gutterElement": {
      display: "flex",
      alignItems: "center",
      justifyContent: "center",
      padding: "0 2px",
    },
    ".walkit-cm-color-input": {
      width: "12px",
      height: "12px",
      padding: "0",
      margin: "0",
      border: "1px solid rgba(203, 213, 225, 0.65)",
      borderRadius: "2px",
      cursor: "pointer",
      appearance: "none",
      WebkitAppearance: "none",
      display: "block",
    },
    ".walkit-cfg-sec": { color: "#5eead4", fontWeight: "600" },
    ".walkit-cfg-key": { color: "#93c5fd" },
    ".walkit-cfg-hex": { color: "#fcd34d" },
    ".walkit-cfg-num": { color: "#c4b5fd" },
    ".walkit-cfg-com": { color: "#68768a", fontStyle: "italic" },
    ".walkit-nav-link": {
      textDecoration: "underline",
      textDecorationColor: "#4ae3b5",
      textUnderlineOffset: "2px",
      cursor: "pointer",
      color: "#6bf0c6 !important",
    },
  },
  { dark: true }
);

const setNavLinkEffect = StateEffect.define<{ from: number; to: number } | null>();

const navLinkField = StateField.define<DecorationSet>({
  create() {
    return Decoration.none;
  },
  update(decos, tr) {
    decos = decos.map(tr.changes);
    for (const e of tr.effects) {
      if (e.is(setNavLinkEffect)) {
        if (!e.value || e.value.from >= e.value.to) {
          return Decoration.none;
        }
        return Decoration.set([
          Decoration.mark({ class: "walkit-nav-link" }).range(e.value.from, e.value.to),
        ]);
      }
    }
    return decos;
  },
  provide: (f) => EditorView.decorations.from(f),
});

const studioHighlightStyle = HighlightStyle.define([
  { tag: [t.comment, t.lineComment, t.blockComment], color: "#68768a", fontStyle: "italic" },
  { tag: [t.tagName, t.keyword, t.controlKeyword, t.definitionKeyword], color: "#5eead4" },
  {
    tag: [t.attributeName, t.typeName, t.className, t.namespace, t.processingInstruction],
    color: "#93c5fd",
  },
  { tag: [t.string, t.attributeValue], color: "#fcd34d" },
  { tag: [t.number, t.integer, t.float, t.bool, t.null], color: "#c4b5fd" },
  { tag: [t.angleBracket, t.punctuation, t.separator], color: "#7dd3fc" },
  { tag: [t.function(t.variableName), t.function(t.propertyName)], color: "#67e8f9" },
  { tag: [t.operator], color: "#94a3b8" },
  { tag: [t.meta], color: "#a5b4fc" },
]);

function toHexByte(n: number): string {
  return Math.max(0, Math.min(255, n | 0))
    .toString(16)
    .padStart(2, "0")
    .toUpperCase();
}

function rgbToHex(r: number, g: number, b: number): string {
  return `#${toHexByte(r)}${toHexByte(g)}${toHexByte(b)}`;
}

function hexToRgb(hex: string): [number, number, number] {
  const h = hex.replace(/^#/, "");
  return [
    parseInt(h.slice(0, 2), 16) || 0,
    parseInt(h.slice(2, 4), 16) || 0,
    parseInt(h.slice(4, 6), 16) || 0,
  ];
}

function findLineColor(lineText: string) {
  const codePart = lineText.split("//")[0];
  const hexMatch = /#([0-9a-fA-F]{6})\b/.exec(codePart);
  if (hexMatch) {
    return {
      hex: hexMatch[0].toUpperCase(),
      relFrom: hexMatch.index,
      relTo: hexMatch.index + hexMatch[0].length,
      format: "hex" as const,
    };
  }
  const xmlRgbMatch =
    /(?:value|color[a-z0-9_]*)\s*=\s*"(\d{1,3}\s*,\s*\d{1,3}\s*,\s*\d{1,3})"/i.exec(codePart);
  if (xmlRgbMatch) {
    const inner = xmlRgbMatch[1];
    const nums = inner.split(",").map((s) => parseInt(s.trim(), 10));
    if (nums.every((n) => !Number.isNaN(n) && n >= 0 && n <= 255)) {
      const innerOffset = xmlRgbMatch[0].indexOf(inner);
      return {
        hex: rgbToHex(nums[0], nums[1], nums[2]),
        relFrom: xmlRgbMatch.index + innerOffset,
        relTo: xmlRgbMatch.index + innerOffset + inner.length,
        format: "rgb" as const,
      };
    }
  }
  const bareRgbMatch =
    /^(\s*)(\d{1,3}\s*,\s*\d{1,3}\s*,\s*\d{1,3})(?=\s|,|\/|;|$)/.exec(codePart);
  if (bareRgbMatch) {
    const inner = bareRgbMatch[2];
    const nums = inner.split(",").map((s) => parseInt(s.trim(), 10));
    if (nums.every((n) => !Number.isNaN(n) && n >= 0 && n <= 255)) {
      return {
        hex: rgbToHex(nums[0], nums[1], nums[2]),
        relFrom: bareRgbMatch[1].length,
        relTo: bareRgbMatch[1].length + inner.length,
        format: "rgb" as const,
      };
    }
  }
  return null;
}

class ColorGutterMarker extends GutterMarker {
  constructor(
    readonly hex: string,
    readonly lineNumber: number,
    readonly format: "hex" | "rgb",
    readonly onPickColor: (lineNumber: number, hex: string, anchor: HTMLElement) => void
  ) {
    super();
  }

  eq(other: GutterMarker): boolean {
    return (
      other instanceof ColorGutterMarker &&
      other.hex === this.hex &&
      other.lineNumber === this.lineNumber &&
      other.format === this.format
    );
  }

  toDOM(): HTMLElement {
    const btn = document.createElement("button");
    btn.type = "button";
    btn.className = "walkit-cm-color-input";
    btn.style.backgroundColor = this.hex.toLowerCase();
    btn.title = `Line ${this.lineNumber}: ${this.hex} (click to edit color live)`;
    btn.setAttribute("aria-label", `Line ${this.lineNumber} color ${this.hex}`);

    btn.addEventListener("click", (e) => {
      e.preventDefault();
      e.stopPropagation();
      this.onPickColor(this.lineNumber, this.hex, btn);
    });
    return btn;
  }
}

function buildConfigHighlightDecorations(view: EditorView): DecorationSet {
  const decos: ReturnType<Decoration["range"]>[] = [];
  const secMark = Decoration.mark({ class: "walkit-cfg-sec" });
  const keyMark = Decoration.mark({ class: "walkit-cfg-key" });
  const hexMark = Decoration.mark({ class: "walkit-cfg-hex" });
  const numMark = Decoration.mark({ class: "walkit-cfg-num" });
  const comMark = Decoration.mark({ class: "walkit-cfg-com" });
  const seen = new Set<number>();

  for (const { from, to } of view.visibleRanges) {
    let pos = from;
    while (pos <= to) {
      const line = view.state.doc.lineAt(pos);
      if (!seen.has(line.number)) {
        seen.add(line.number);
        const text = line.text;
        const trimmed = text.trimStart();
        if (trimmed.startsWith("[") && trimmed.includes("]")) {
          decos.push(secMark.range(line.from, line.to));
        } else if (trimmed.startsWith("//") || trimmed.startsWith(";")) {
          decos.push(comMark.range(line.from, line.to));
        } else {
          const cIdx = text.indexOf("//");
          const codeEnd = cIdx >= 0 ? cIdx : text.length;
          const code = text.slice(0, codeEnd);
          const eq = code.indexOf("=");
          if (eq > 0) {
            decos.push(keyMark.range(line.from, line.from + eq));
            const valPart = code.slice(eq + 1);
            const hIdx = valPart.indexOf("#");
            if (hIdx >= 0) {
              decos.push(hexMark.range(line.from + eq + 1 + hIdx, line.from + codeEnd));
            }
          } else {
            const bm = /^(\s*)(\d{1,3}\s*,\s*\d{1,3}\s*,\s*\d{1,3})/.exec(code);
            if (bm) {
              const s = line.from + bm[1].length;
              decos.push(numMark.range(s, s + bm[2].length));
            }
          }
          if (cIdx >= 0) {
            decos.push(comMark.range(line.from + cIdx, line.to));
          }
        }
      }
      if (line.to >= to) break;
      pos = line.to + 1;
    }
  }
  return Decoration.set(decos, true);
}

const configHighlightExt = ViewPlugin.fromClass(
  class {
    decorations: DecorationSet;
    constructor(view: EditorView) {
      this.decorations = buildConfigHighlightDecorations(view);
    }
    update(update: ViewUpdate) {
      if (update.docChanged || update.viewportChanged) {
        this.decorations = buildConfigHighlightDecorations(update.view);
      }
    }
  },
  { decorations: (v) => v.decorations }
);

export const CodeStudio: React.FC<CodeStudioProps> = ({
  client,
  summary,
  openTabs,
  activePath,
  projectRev = 0,
  jumpLine,
  onSelectTab,
  onCloseTab,
  onOpenFile,
  onSummaryChange,
  onTextMutated,
  onOpenDocsTarget,
  onNotify,
}) => {
  const hostRef = useRef<HTMLDivElement>(null);
  const viewRef = useRef<EditorView | null>(null);
  const langCompRef = useRef(new Compartment());
  const readOnlyCompRef = useRef(new Compartment());
  const activePathRef = useRef(activePath);
  const suppressRef = useRef(false);
  const hasDirtyRef = useRef(false);
  const colorTimerRef = useRef<number | null>(null);
  const colorPickerRef = useRef<HTMLInputElement>(null);
  const colorPickerTargetRef = useRef<{ lineNumber: number; path: string | null } | null>(null);

  // Keep latest callbacks in refs so EditorView mounts once and never resets on 60fps ticks
  const callbacksRef = useRef({
    onSummaryChange,
    onTextMutated,
    onOpenDocsTarget,
    onOpenFile,
    onNotify,
  });
  callbacksRef.current = {
    onSummaryChange,
    onTextMutated,
    onOpenDocsTarget,
    onOpenFile,
    onNotify,
  };

  const [dirtyMap, setDirtyMap] = useState<Record<string, boolean>>({});
  const [cursorPos, setCursorPos] = useState({ line: 1, col: 1 });
  const [makiViewMode, setMakiViewMode] = useState<"decompiled" | "bytecode">(
    () => loadUiPrefs().codeMakiView || "decompiled"
  );

  useEffect(() => {
    patchUiPrefs({ codeMakiView: makiViewMode });
  }, [makiViewMode]);

  activePathRef.current = activePath;

  const applyAndRebuild = useCallback(
    (notify = true) => {
      const path = activePathRef.current;
      const view = viewRef.current;
      if (!path || !view || path.toLowerCase().endsWith(".maki")) return;
      const text = view.state.doc.toString();
      const next = client.writeText(path, text, true);
      hasDirtyRef.current = false;
      setDirtyMap((prev) => ({ ...prev, [path]: false }));
      callbacksRef.current.onSummaryChange(next);
      if (notify) {
        callbacksRef.current.onNotify(
          next.build_error ? `Build error in ${path}` : `Saved & rebuilt ${path}`
        );
      }
    },
    [client]
  );

  const scheduleLiveColorRebuild = useCallback(() => {
    if (colorTimerRef.current) window.clearTimeout(colorTimerRef.current);
    colorTimerRef.current = window.setTimeout(() => {
      applyAndRebuild(false);
    }, 100);
  }, [applyAndRebuild]);

  const openColorPicker = useCallback(
    (lineNumber: number, hex: string, anchor: HTMLElement) => {
      const picker = colorPickerRef.current;
      if (!picker) return;
      const rect = anchor.getBoundingClientRect();
      colorPickerTargetRef.current = { lineNumber, path: activePathRef.current };
      picker.style.left = `${rect.left}px`;
      picker.style.top = `${rect.top}px`;
      picker.value = hex.toLowerCase();
      if (typeof picker.showPicker === "function") {
        try {
          picker.showPicker();
          return;
        } catch {
          // Fall back to click() if showPicker is disallowed
        }
      }
      picker.click();
    },
    []
  );

  const handleColorPickerInput = useCallback(
    (e: React.FormEvent<HTMLInputElement>) => {
      const view = viewRef.current;
      const target = colorPickerTargetRef.current;
      if (!view || !target || target.path !== activePathRef.current) return;
      if (target.lineNumber > view.state.doc.lines) return;
      const line = view.state.doc.line(target.lineNumber);
      const match = findLineColor(line.text);
      if (!match) return;
      const nextHex = e.currentTarget.value.toUpperCase();
      const [r, g, b] = hexToRgb(nextHex);
      const replacement = match.format === "hex" ? nextHex : `${r},${g},${b}`;
      view.dispatch({
        changes: {
          from: line.from + match.relFrom,
          to: line.from + match.relTo,
          insert: replacement,
        },
      });
      scheduleLiveColorRebuild();
    },
    [scheduleLiveColorRebuild]
  );

  const langForPath = (path: string) => {
    const lc = path.toLowerCase();
    if (lc.endsWith(".xml")) return xml({ autoCloseTags: true });
    if (lc.endsWith(".m") || lc.endsWith(".mi") || lc.endsWith(".maki")) return cpp();
    if (lc.endsWith(".txt") || lc.endsWith(".ini") || lc.endsWith(".cfg")) {
      return configHighlightExt;
    }
    return [];
  };

  const readContentForPath = useCallback(
    (path: string, makiMode: "decompiled" | "bytecode" = "decompiled") => {
      if (!path) return "";
      if (path.toLowerCase().endsWith(".maki")) {
        return makiMode === "decompiled"
          ? client.decompileScript(path)
          : client.disassembleScript(path);
      }
      return client.readText(path) ?? "";
    },
    [client]
  );

  // Mount CodeMirror 6 once inside its dedicated DOM panel
  useEffect(() => {
    if (!hostRef.current) return;

    const completionSource = (context: CompletionContext) => {
      const path = activePathRef.current;
      if (!path) return null;
      const lc = path.toLowerCase();
      if (!lc.endsWith(".xml") && !lc.endsWith(".m") && !lc.endsWith(".mi")) return null;
      const docText = context.state.doc.toString();
      const pos = context.pos;
      const beforeChar = pos > 0 ? docText[pos - 1] : "";
      const autoTrigger =
        beforeChar === "<" ||
        beforeChar === "." ||
        beforeChar === '"' ||
        beforeChar === "/" ||
        beforeChar === "#" ||
        /[a-zA-Z0-9_:-]/.test(beforeChar);
      if (!context.explicit && !autoTrigger) return null;

      try {
        const parsed = client.completeCode(path, docText, pos, context.explicit);
        if (!parsed || parsed.items.length === 0) return null;
        return {
          from: parsed.from,
          to: parsed.to,
          filter: false,
          options: parsed.items.map((it) => ({
            label: it.label,
            detail: it.kind || "",
            info: it.desc || "",
            type: (() => {
              const k = it.kind.toLowerCase();
              if (k.includes("keyword") || k.includes("directive")) return "keyword";
              if (k.includes("function")) return "function";
              if (k.includes("event") || k.includes("->")) return "method";
              if (k.includes("class") || k === "type") return "class";
              if (k.includes("var")) return "variable";
              if (k.includes("constant")) return "constant";
              return "property";
            })(),
            apply(view: EditorView, _c: unknown, from: number, to: number) {
              const insert = it.apply || it.label;
              const anchor = Math.max(from, from + insert.length - (it.cursorBack || 0));
              view.dispatch({
                changes: { from, to, insert },
                selection: { anchor },
              });
            },
          })),
        };
      } catch {
        return null;
      }
    };

    const walkitHover = hoverTooltip((view, pos) => {
      const path = activePathRef.current;
      if (!path) return null;
      const info = client.hoverCode(path, view.state.doc.toString(), pos);
      if (!info) return null;
      return {
        pos,
        above: true,
        create() {
          const dom = document.createElement("div");
          dom.style.cssText =
            "padding:8px 10px;max-width:380px;font-family:-apple-system,BlinkMacSystemFont,'Segoe UI',Roboto,sans-serif;";
          const hdr = document.createElement("div");
          hdr.style.cssText =
            "display:flex;align-items:center;gap:8px;margin-bottom:4px;flex-wrap:wrap;";
          const title = document.createElement("strong");
          title.textContent = info.title;
          title.style.cssText =
            "color:#5eead4;font-family:ui-monospace,SFMono-Regular,Menlo,monospace;font-size:12px;";
          hdr.appendChild(title);
          if (info.badge) {
            const badge = document.createElement("span");
            badge.textContent = info.badge;
            badge.style.cssText =
              "color:#93c5fd;font-size:11px;font-family:ui-monospace,monospace;background:#1e293b;padding:1px 6px;border-radius:4px;";
            hdr.appendChild(badge);
          }
          dom.appendChild(hdr);
          if (info.extra) {
            const extra = document.createElement("div");
            extra.textContent = info.extra;
            extra.style.cssText =
              "color:#fcd34d;font-size:11.5px;margin-bottom:4px;line-height:1.4;";
            dom.appendChild(extra);
          }
          if (info.summary) {
            const sum = document.createElement("div");
            sum.textContent = info.summary;
            sum.style.cssText = "color:#cbd5e1;font-size:11.5px;line-height:1.45;";
            dom.appendChild(sum);
          }
          if (info.docTarget || info.jumpFile) {
            const actions = document.createElement("div");
            actions.style.cssText = "margin-top:6px;display:flex;gap:6px;";
            if (info.docTarget) {
              const btn = document.createElement("button");
              btn.type = "button";
              btn.textContent = "? Full Docs";
              btn.style.cssText =
                "background:#172634;color:#5eead4;border:1px solid #2e5d56;border-radius:4px;padding:2px 8px;font-size:11px;cursor:pointer;";
              btn.onclick = () => {
                callbacksRef.current.onOpenDocsTarget(
                  info.docKind === "maki" ? "maki" : "xml",
                  info.docTarget
                );
              };
              actions.appendChild(btn);
            }
            if (info.jumpFile) {
              const btn = document.createElement("button");
              btn.type = "button";
              btn.textContent = `Go to ${info.jumpFile}:${info.jumpLine}`;
              btn.style.cssText =
                "background:#172634;color:#fcd34d;border:1px solid #6b5a2b;border-radius:4px;padding:2px 8px;font-size:11px;cursor:pointer;";
              btn.onclick = () => {
                callbacksRef.current.onOpenFile(info.jumpFile, info.jumpLine || 1);
              };
              actions.appendChild(btn);
            }
            dom.appendChild(actions);
          }
          return { dom };
        },
      };
    });

    const colorGutter = gutter({
      class: "walkit-cm-color-gutter",
      lineMarker(view, block) {
        const line = view.state.doc.lineAt(block.from);
        const m = findLineColor(line.text);
        if (!m) return null;
        return new ColorGutterMarker(m.hex, line.number, m.format, openColorPicker);
      },
      lineMarkerChange(update) {
        return update.docChanged;
      },
    });

    const studioKeymap = Prec.highest(
      keymap.of([
        {
          key: "Mod-s",
          run() {
            applyAndRebuild(true);
            return true;
          },
        },
        {
          key: "Mod-Enter",
          run() {
            applyAndRebuild(true);
            return true;
          },
        },
        {
          key: "Ctrl-Space",
          run(view) {
            return startCompletion(view);
          },
        },
      ])
    );

    let lastMouse: { x: number; y: number } | null = null;
    const updateNavLinkAt = (view: EditorView, x: number, y: number) => {
      const path = activePathRef.current;
      if (!path) return;
      const pos = view.posAtCoords({ x, y });
      if (pos === null) {
        if (view.state.field(navLinkField).size > 0) {
          view.dispatch({ effects: setNavLinkEffect.of(null) });
        }
        return;
      }
      const ref = client.resolveCodeRef(path, view.state.doc.toString(), pos);
      if (ref && ref.to > ref.from) {
        view.dispatch({ effects: setNavLinkEffect.of({ from: ref.from, to: ref.to }) });
      } else if (view.state.field(navLinkField).size > 0) {
        view.dispatch({ effects: setNavLinkEffect.of(null) });
      }
    };

    const cmdClickNavHandlers = EditorView.domEventHandlers({
      mousemove(e, view) {
        lastMouse = { x: e.clientX, y: e.clientY };
        const path = activePathRef.current;
        if (!(e.metaKey || e.ctrlKey) || !path) {
          if (view.state.field(navLinkField).size > 0) {
            view.dispatch({ effects: setNavLinkEffect.of(null) });
          }
          return false;
        }
        updateNavLinkAt(view, e.clientX, e.clientY);
        return false;
      },
      mouseleave(_e, view) {
        lastMouse = null;
        if (view.state.field(navLinkField).size > 0) {
          view.dispatch({ effects: setNavLinkEffect.of(null) });
        }
        return false;
      },
      mousedown(e, view) {
        const path = activePathRef.current;
        if (!(e.metaKey || e.ctrlKey) || e.button !== 0 || !path) return false;
        const pos = view.posAtCoords({ x: e.clientX, y: e.clientY });
        if (pos === null) return false;
        const ref = client.resolveCodeRef(path, view.state.doc.toString(), pos);
        if (!ref) return false;
        e.preventDefault();
        view.dispatch({ effects: setNavLinkEffect.of(null) });
        if (ref.kind === "file" && ref.targetFile) {
          callbacksRef.current.onOpenFile(ref.targetFile);
          callbacksRef.current.onNotify(ref.label);
          return true;
        }
        if (ref.kind === "xml_def" && ref.targetFile) {
          callbacksRef.current.onOpenFile(ref.targetFile, ref.targetLine || 1);
          callbacksRef.current.onNotify(ref.label);
          return true;
        }
        if (ref.kind === "doc" && ref.docTarget) {
          callbacksRef.current.onOpenDocsTarget(
            ref.docKind === "maki" ? "maki" : "xml",
            ref.docTarget
          );
          return true;
        }
        return false;
      },
    });

    const initialText = readContentForPath(activePathRef.current);
    const initialReadOnly = activePathRef.current.toLowerCase().endsWith(".maki");
    const view = new EditorView({
      state: EditorState.create({
        doc: initialText,
        extensions: [
          studioKeymap,
          EditorView.contentAttributes.of({
            spellcheck: "false",
            autocorrect: "off",
            autocapitalize: "off",
          }),
          navLinkField,
          cmdClickNavHandlers,
          lineNumbers(),
          colorGutter,
          highlightActiveLineGutter(),
          foldGutter(),
          history(),
          drawSelection(),
          dropCursor(),
          EditorState.allowMultipleSelections.of(true),
          indentUnit.of("  "),
          indentOnInput(),
          bracketMatching(),
          closeBrackets(),
          rectangularSelection(),
          highlightActiveLine(),
          highlightSelectionMatches(),
          autocompletion({
            override: [completionSource],
            activateOnTyping: true,
            maxRenderedOptions: 24,
          }),
          walkitHover,
          langCompRef.current.of(
            activePathRef.current ? langForPath(activePathRef.current) : []
          ),
          readOnlyCompRef.current.of(EditorState.readOnly.of(initialReadOnly)),
          studioTheme,
          syntaxHighlighting(studioHighlightStyle),
          keymap.of([
            ...closeBracketsKeymap,
            ...defaultKeymap,
            ...searchKeymap,
            ...historyKeymap,
            ...foldKeymap,
            ...completionKeymap,
            indentWithTab,
          ]),
          EditorView.updateListener.of((update) => {
            if (suppressRef.current) return;
            if (update.docChanged) {
              const p = activePathRef.current;
              if (p && !p.toLowerCase().endsWith(".maki")) {
                client.writeText(p, update.state.doc.toString(), false);
                hasDirtyRef.current = true;
                setDirtyMap((prev) => (prev[p] ? prev : { ...prev, [p]: true }));
                callbacksRef.current.onTextMutated?.(p);
              }
            }
            if (update.selectionSet || update.docChanged) {
              const head = update.state.selection.main.head;
              const line = update.state.doc.lineAt(head);
              setCursorPos({ line: line.number, col: head - line.from + 1 });
            }
          }),
        ],
      }),
      parent: hostRef.current,
    });

    viewRef.current = view;
    const onKeyDown = (e: KeyboardEvent) => {
      if ((e.key === "Meta" || e.key === "Control") && lastMouse) {
        updateNavLinkAt(view, lastMouse.x, lastMouse.y);
      }
    };
    const onKeyUp = (e: KeyboardEvent) => {
      if (e.key === "Meta" || e.key === "Control") {
        if (view.state.field(navLinkField).size > 0) {
          view.dispatch({ effects: setNavLinkEffect.of(null) });
        }
      }
    };
    window.addEventListener("keydown", onKeyDown);
    window.addEventListener("keyup", onKeyUp);
    return () => {
      window.removeEventListener("keydown", onKeyDown);
      window.removeEventListener("keyup", onKeyUp);
      if (hasDirtyRef.current) {
        hasDirtyRef.current = false;
        callbacksRef.current.onSummaryChange(client.rebuild());
      }
      view.destroy();
      viewRef.current = null;
    };
  }, [client, applyAndRebuild, openColorPicker, readContentForPath]);

  // Load text whenever activePath, projectRev, or makiViewMode changes
  useEffect(() => {
    const view = viewRef.current;
    if (!view || !activePath) return;
    const text = readContentForPath(activePath, makiViewMode);
    const isBinaryMaki = activePath.toLowerCase().endsWith(".maki");
    suppressRef.current = true;
    try {
      view.dispatch({
        changes: { from: 0, to: view.state.doc.length, insert: text },
        effects: [
          langCompRef.current.reconfigure(langForPath(activePath)),
          readOnlyCompRef.current.reconfigure(EditorState.readOnly.of(isBinaryMaki)),
        ],
      });
      if (jumpLine && jumpLine >= 1) {
        const clamped = Math.min(jumpLine, view.state.doc.lines);
        const line = view.state.doc.line(clamped);
        view.dispatch({
          selection: { anchor: line.from },
          effects: EditorView.scrollIntoView(line.from, { y: "center" }),
        });
        view.focus();
      }
    } finally {
      suppressRef.current = false;
    }
  }, [client, activePath, projectRev, makiViewMode, jumpLine, readContentForPath]);

  const isViscolor = activePath.toLowerCase().endsWith("viscolor.txt");
  const isCompiledMaki = activePath.toLowerCase().endsWith(".maki");
  const activeFileEntry = summary.files.find(
    (f) => f.path.toLowerCase() === activePath.toLowerCase()
  );
  const overriddenBy = activeFileEntry?.overridden_by ?? null;
  const matchingSourcePath = isCompiledMaki
    ? activePath.replace(/\.maki$/i, ".m")
    : "";
  const hasMatchingSource =
    isCompiledMaki &&
    summary.files.some((f) => f.path.toLowerCase() === matchingSourcePath.toLowerCase());

  const applyVisPreset = (content: string, label: string) => {
    const view = viewRef.current;
    if (!view || !activePath) return;
    view.dispatch({
      changes: { from: 0, to: view.state.doc.length, insert: content },
    });
    const next = client.writeText(activePath, content, true);
    setDirtyMap((prev) => ({ ...prev, [activePath]: false }));
    onSummaryChange(next);
    onNotify(`Applied ${label} palette to ${activePath}`);
  };

  const textFiles = useMemo(
    () =>
      summary.files.filter(
        (f) => f.kind === "xml" || f.kind === "maki" || f.kind === "config" || f.kind === "text"
      ),
    [summary.files]
  );

  return (
    <div className="h-full flex flex-col bg-[#0c0f15] overflow-hidden">
      {/* Multi-tab Bar + Actions */}
      <div className="h-9 bg-[#11151d] border-b border-[#222938] flex items-center gap-1 px-1.5 shrink-0">
        <div className="flex-1 flex items-center gap-1 overflow-x-auto min-w-0 py-0.5">
          {openTabs.map((tabPath) => {
            const active = tabPath === activePath;
            const dirty = !!dirtyMap[tabPath];
            const shortName = tabPath.split("/").pop() || tabPath;
            return (
              <div
                key={tabPath}
                onClick={() => onSelectTab(tabPath)}
                title={tabPath}
                className={`group flex items-center gap-1.5 px-2.5 py-0.5 rounded-md text-[12px] font-mono-code cursor-pointer shrink-0 border transition-colors ${
                  active
                    ? "bg-[#1a2433] text-[#6bf0c6] border-[#4ae3b5]/35"
                    : "border-transparent text-slate-400 hover:text-slate-200 hover:bg-[#171d29]"
                }`}
              >
                <span>{shortName}</span>
                {dirty && <span className="w-1.5 h-1.5 rounded-full bg-amber-400" />}
                {openTabs.length > 1 && (
                  <button
                    type="button"
                    onClick={(e) => {
                      e.stopPropagation();
                      onCloseTab(tabPath);
                    }}
                    className="opacity-50 group-hover:opacity-100 hover:text-rose-300"
                  >
                    <X className="w-3 h-3" />
                  </button>
                )}
              </div>
            );
          })}
        </div>

        <div className="flex items-center gap-1.5 shrink-0 pl-2 border-l border-[#222938]">
          <button
            type="button"
            onClick={() =>
              onOpenDocsTarget(
                activePath.toLowerCase().endsWith(".m") ? "maki" : "xml",
                ""
              )
            }
            title="Open XML & MAKI API Reference"
            className="flex items-center gap-1 px-2 py-1 rounded text-[11.5px] text-sky-300 hover:bg-[#1a2232]"
          >
            <BookOpen className="w-3.5 h-3.5" />
            <span className="hidden sm:inline">API Ref</span>
          </button>

          {!isCompiledMaki && (
            <button
              type="button"
              onClick={() => applyAndRebuild(true)}
              title={`Save file, compile MAKI scripts, and rebuild live skin (${MOD_KEY}+S / ${MOD_KEY}+Enter)`}
              className="flex items-center gap-1 px-2.5 py-1 rounded-md bg-[#1a433b] hover:bg-[#22584d] border border-[#368875] text-[#e6fff7] text-[11.5px] font-medium"
            >
              <Play className="w-3 h-3" />
              <span>Apply &amp; Run</span>
            </button>
          )}
        </div>
      </div>

      {/* Compiled .maki Decompiled / Bytecode Banner (read-only) */}
      {isCompiledMaki && (
        <div className="px-3 py-1.5 bg-sky-500/10 border-b border-sky-500/30 flex flex-wrap items-center gap-2 text-[11.5px] shrink-0">
          <Cpu className="w-3.5 h-3.5 text-sky-400 shrink-0" />
          <span className="font-mono-code text-[10.5px] font-semibold px-1.5 py-0.5 rounded bg-sky-500/20 text-sky-200 border border-sky-500/35 flex items-center gap-1">
            <Lock className="w-2.5 h-2.5" /> Read-Only .maki
          </span>

          <div className="flex items-center bg-[#0b0e14] border border-[#243248] rounded-md p-0.5 text-[11px]">
            <button
              type="button"
              onClick={() => setMakiViewMode("decompiled")}
              className={`px-2 py-0.5 rounded transition-colors ${
                makiViewMode === "decompiled"
                  ? "bg-[#1a3a35] text-[#6bf0c6] font-medium"
                  : "text-slate-400 hover:text-slate-200"
              }`}
            >
              Decompiled .m
            </button>
            <button
              type="button"
              onClick={() => setMakiViewMode("bytecode")}
              className={`px-2 py-0.5 rounded transition-colors ${
                makiViewMode === "bytecode"
                  ? "bg-[#1a2b40] text-sky-300 font-medium"
                  : "text-slate-400 hover:text-slate-200"
              }`}
            >
              Bytecode
            </button>
          </div>

          <span className="text-slate-400 hidden lg:inline">
            {overriddenBy
              ? `Overridden by edited ${overriddenBy} (preview & export compile .m).`
              : makiViewMode === "decompiled"
                ? "Reconstructed readable MAKI source (identifiers synthesized)."
                : "Raw MAKI VM bytecode disassembly."}
          </span>

          <div className="ml-auto flex items-center gap-1.5">
            {hasMatchingSource ? (
              <button
                type="button"
                onClick={() => onOpenFile(matchingSourcePath)}
                className="px-2 py-0.5 rounded bg-[#1a433b] hover:bg-[#22584d] border border-[#368875] text-[#e6fff7] text-[11px] font-medium"
              >
                Edit Source ({matchingSourcePath})
              </button>
            ) : (
              <button
                type="button"
                onClick={() => {
                  try {
                    const res = client.extractMakiSource(activePath);
                    onSummaryChange(res.summary);
                    onOpenFile(res.path);
                    onNotify(`Extracted editable MAKI source to ${res.path}`);
                  } catch (e) {
                    onNotify(String(e));
                  }
                }}
                title="Decompile this .maki into an editable .m source file in the project"
                className="flex items-center gap-1 px-2 py-0.5 rounded bg-[#1a433b] hover:bg-[#22584d] border border-[#368875] text-[#e6fff7] text-[11px] font-medium"
              >
                <FilePlus2 className="w-3 h-3" />
                <span>Extract to {matchingSourcePath}</span>
              </button>
            )}
          </div>
        </div>
      )}

      {/* Special viscolor.txt Quick Palette Presets */}
      {isViscolor && (
        <div className="px-3 py-1.5 bg-[#101621] border-b border-[#222a3a] flex flex-wrap items-center gap-2 text-[11.5px] shrink-0">
          <Sparkles className="w-3.5 h-3.5 text-[#4ae3b5]" />
          <span className="text-slate-300 font-medium">Visualizer Palette:</span>
          <button
            type="button"
            onClick={() => applyVisPreset(WINAMP_CLASSIC_VISCOLOR, "Winamp Classic")}
            className="px-2 py-0.5 rounded bg-[#182230] hover:bg-[#223044] border border-[#2f425c] text-amber-200 text-[11px]"
          >
            Winamp Classic (Green/Yellow/Red)
          </button>
          <button
            type="button"
            onClick={() => applyVisPreset(WALKIT_MINT_VISCOLOR, "Walkit Mint")}
            className="px-2 py-0.5 rounded bg-[#162826] hover:bg-[#1d3633] border border-[#2b5750] text-[#6bf0c6] text-[11px]"
          >
            Walkit Mint
          </button>
          <span className="text-slate-500 text-[11px] ml-auto">
            Click any swatch in the left gutter to recolor live
          </span>
        </div>
      )}

      {/* Build Error Banner */}
      {summary.build_error && (
        <div className="px-3 py-2 bg-rose-950/60 border-b border-rose-500/40 flex items-start gap-2 text-[12px] text-rose-200 shrink-0">
          <AlertCircle className="w-4 h-4 text-rose-400 shrink-0 mt-0.5" />
          <span className="font-mono-code break-all">{summary.build_error}</span>
        </div>
      )}

      {/* CodeMirror 6 Mount Container */}
      <div className="flex-1 min-h-0 relative">
        {!activePath ? (
          <div className="h-full flex items-center justify-center p-6">
            <div className="text-center space-y-3 max-w-sm">
              <Code2 className="w-8 h-8 text-[#4ae3b5] mx-auto" />
              <div className="text-[13.5px] font-semibold text-slate-200">
                Select a code or config file
              </div>
              <div className="flex flex-wrap justify-center gap-1.5">
                {textFiles.slice(0, 8).map((f) => (
                  <button
                    key={f.path}
                    type="button"
                    onClick={() => onOpenFile(f.path)}
                    className="px-2.5 py-1 rounded bg-[#171d29] hover:bg-[#20293b] border border-[#2a3448] text-[11.5px] font-mono-code text-teal-300"
                  >
                    {f.path}
                  </button>
                ))}
              </div>
            </div>
          </div>
        ) : null}
        <div
          ref={hostRef}
          className={`w-full h-full ${activePath ? "block" : "hidden"}`}
        />
        <input
          ref={colorPickerRef}
          type="color"
          tabIndex={-1}
          aria-hidden="true"
          onInput={handleColorPickerInput}
          className="fixed opacity-0 pointer-events-none w-3 h-3 p-0 border-0"
          style={{ left: -9999, top: -9999 }}
        />
      </div>

      {/* Bottom Code Status Strip */}
      <div className="h-6 px-3 bg-[#11151d] border-t border-[#202736] flex items-center justify-between text-[11px] font-mono-code text-slate-500 shrink-0">
        <span className="truncate">{activePath || "No file open"}</span>
        <div className="flex items-center gap-3 shrink-0">
          <span>
            Ln {cursorPos.line}, Col {cursorPos.col}
          </span>
          <span>Ctrl+Space: Autocomplete</span>
          <span>{MOD_KEY}+Click: Go to Ref</span>
          <span>{MOD_KEY}+S: Apply &amp; Run</span>
        </div>
      </div>
    </div>
  );
};
