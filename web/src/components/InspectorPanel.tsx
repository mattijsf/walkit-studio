// SPDX-License-Identifier: GPL-3.0-or-later

import React, { useState } from "react";
import {
  AlertTriangle,
  BookOpen,
  Code2,
  Copy,
  Crosshair,
  FileCode,
  Layers,
  Paintbrush,
  Palette,
  Sparkles,
  X,
} from "lucide-react";
import type { ObjectInspection, ProjectSummary } from "../types/studio";
import { ALT_KEY_NAME, copyToClipboard } from "../lib/session";

interface InspectorPanelProps {
  summary: ProjectSummary;
  inspection: ObjectInspection | null;
  onPaintAsset: (file: string, zoneId?: string) => void;
  onJumpToCode: (file: string, line?: number) => void;
  onLiveSetParam: (objId: number, key: string, value: string) => void;
  onSelectColorTheme: (theme: string) => void;
  onOpenThemeEditor: () => void;
  onOpenDocsTarget: (kind: "xml" | "classic" | "maki", target: string, zoneId?: string) => void;
  onEnablePickMode: () => void;
  onClearSelection: () => void;
  onNotify: (msg: string) => void;
}

export const InspectorPanel: React.FC<InspectorPanelProps> = ({
  summary,
  inspection,
  onPaintAsset,
  onJumpToCode,
  onLiveSetParam,
  onSelectColorTheme,
  onOpenThemeEditor,
  onOpenDocsTarget,
  onEnablePickMode,
  onClearSelection,
  onNotify,
}) => {
  const [newAttrKey, setNewAttrKey] = useState("");
  const [newAttrVal, setNewAttrVal] = useState("");

  return (
    <div className="h-full flex flex-col bg-[#11151d] border-l border-[#222938] overflow-hidden">
      {/* Header */}
      <div className="h-9 px-3 border-b border-[#222938] flex items-center justify-between shrink-0">
        <span className="text-[11.5px] font-semibold uppercase tracking-wider text-slate-400">
          Inspector
        </span>
        <div className="flex items-center gap-1">
          {inspection && (
            <button
              type="button"
              onClick={onClearSelection}
              title="Clear selected element (Esc)"
              className="flex items-center gap-1 text-[11px] text-slate-400 hover:text-amber-300 px-1.5 py-0.5 rounded hover:bg-[#1a2232]"
            >
              <X className="w-3 h-3" />
              <span>Clear</span>
            </button>
          )}
          {!summary.is_classic && (
            <button
              type="button"
              onClick={onOpenThemeEditor}
              title="Edit <gammaset> color themes"
              className="flex items-center gap-1 text-[11px] text-amber-300 hover:text-amber-200 px-1.5 py-0.5 rounded hover:bg-[#1a2232]"
            >
              <Palette className="w-3 h-3" />
              <span>Themes</span>
            </button>
          )}
        </div>
      </div>

      <div className="flex-1 overflow-y-auto p-3 space-y-4">
        {/* Color Theme Quick Switcher (Modern) */}
        {!summary.is_classic && summary.color_themes.length > 0 && (
          <section className="space-y-1.5 pb-3 border-b border-[#1d2432]">
            <div className="flex items-center justify-between text-[11px] font-semibold uppercase tracking-wider text-slate-500">
              <span>Active Color Theme</span>
              <span className="font-mono-code text-slate-600">{summary.color_themes.length}</span>
            </div>
            <select
              value={summary.active_color_theme || ""}
              onChange={(e) => onSelectColorTheme(e.target.value)}
              className="w-full bg-[#0b0e14] border border-[#263044] focus:border-[#4ae3b5] rounded-md px-2 py-1.5 text-[12px] text-slate-200 outline-none"
            >
              {summary.color_themes.map((t) => (
                <option key={t} value={t}>
                  {t}
                </option>
              ))}
            </select>
          </section>
        )}

        {/* Selected Element Details */}
        {!inspection ? (
          <div className="py-8 px-3 text-center space-y-3">
            <div className="w-10 h-10 rounded-xl bg-[#161d2a] border border-[#263145] flex items-center justify-center mx-auto">
              <Crosshair className="w-5 h-5 text-[#4ae3b5]" />
            </div>
            <div className="text-[13px] font-medium text-slate-200">No element selected</div>
            <p className="text-[11.5px] text-slate-500 leading-relaxed">
              Use <strong className="text-slate-300">Pick</strong> mode, hold{" "}
              <kbd className="font-mono-code px-1 py-0.5 rounded bg-[#182030] text-slate-300">
                {ALT_KEY_NAME}
              </kbd>{" "}
              while hovering the live player, or click any node in the{" "}
              <strong className="text-slate-300">Layers</strong> tree.
            </p>
            <button
              type="button"
              onClick={onEnablePickMode}
              className="inline-flex items-center gap-1.5 px-3 py-1.5 rounded-lg bg-[#193b35] hover:bg-[#1f4b43] border border-[#347a6c] text-[#6bf0c6] text-[12px] font-medium transition-colors"
            >
              <Crosshair className="w-3.5 h-3.5" />
              <span>Enable Pick Mode</span>
            </button>
          </div>
        ) : (
          <>
            {/* Element Identity */}
            <section className="space-y-2 pb-3 border-b border-[#1d2432]">
              <div className="flex items-start justify-between gap-2">
                <div className="min-w-0">
                  <div className="flex items-center gap-1.5 flex-wrap">
                    <span className="text-[10.5px] font-mono-code px-1.5 py-0.5 rounded bg-teal-500/15 text-teal-300 border border-teal-500/30">
                      &lt;{inspection.node.tag}&gt;
                    </span>
                    <span className="text-[10.5px] font-mono-code px-1.5 py-0.5 rounded bg-sky-500/15 text-sky-300">
                      {inspection.node.class_name}
                    </span>
                  </div>
                  <div className="mt-1.5 text-[13.5px] font-semibold font-mono-code text-slate-100 break-all">
                    {inspection.classic_zone_label || inspection.node.id || `#${inspection.node.obj_id}`}
                  </div>
                </div>
                <button
                  type="button"
                  onClick={async () => {
                    const txt =
                      inspection.classic_zone_id || inspection.node.id || inspection.node.tag;
                    await copyToClipboard(txt);
                    onNotify(`Copied "${txt}"`);
                  }}
                  title="Copy element ID"
                  className="p-1 rounded hover:bg-[#1d2535] text-slate-400 hover:text-white shrink-0"
                >
                  <Copy className="w-3.5 h-3.5" />
                </button>
              </div>

              {/* Geometry Readout Grid */}
              <div className="grid grid-cols-4 gap-1.5 pt-1">
                {[
                  { k: "X", v: inspection.node.rect.left },
                  { k: "Y", v: inspection.node.rect.top },
                  { k: "W", v: inspection.node.rect.width },
                  { k: "H", v: inspection.node.rect.height },
                ].map((m) => (
                  <div
                    key={m.k}
                    className="bg-[#0b0e14] border border-[#1f2636] rounded px-2 py-1 flex items-center justify-between text-[11px] font-mono-code"
                  >
                    <span className="text-slate-500">{m.k}</span>
                    <span className="text-slate-200">{m.v}</span>
                  </div>
                ))}
              </div>

              {/* Quick Jump Buttons */}
              <div className="flex flex-wrap gap-1.5 pt-1">
                {(inspection.classic_sheet || inspection.bitmaps.length > 0) && (
                  <button
                    type="button"
                    onClick={() =>
                      onPaintAsset(
                        inspection.classic_sheet || inspection.bitmaps[0].file,
                        inspection.classic_zone_id || inspection.bitmaps[0]?.id
                      )
                    }
                    className="flex items-center gap-1.5 px-2.5 py-1 rounded-md bg-[#1a433b] hover:bg-[#21554b] border border-[#368875] text-[#d6fff2] text-[11.5px] font-medium transition-colors"
                  >
                    <Paintbrush className="w-3.5 h-3.5" />
                    <span>Paint Sprite</span>
                  </button>
                )}

                {inspection.xml_file && (
                  <button
                    type="button"
                    onClick={() =>
                      onJumpToCode(inspection.xml_file!, inspection.xml_line ?? undefined)
                    }
                    className="flex items-center gap-1.5 px-2.5 py-1 rounded-md bg-[#1a2232] hover:bg-[#222d42] border border-[#2f3b52] text-amber-300 text-[11.5px] font-medium transition-colors"
                  >
                    <Code2 className="w-3.5 h-3.5" />
                    <span>
                      {inspection.xml_file}:{inspection.xml_line}
                    </span>
                  </button>
                )}

                {(inspection.classic_sheet || inspection.modern_doc_tag) && (
                  <button
                    type="button"
                    onClick={() => {
                      if (inspection.classic_sheet) {
                        onOpenDocsTarget(
                          "classic",
                          inspection.classic_sheet,
                          inspection.classic_zone_id ?? undefined
                        );
                      } else if (inspection.modern_doc_tag) {
                        onOpenDocsTarget("xml", inspection.modern_doc_tag);
                      }
                    }}
                    className="flex items-center gap-1 px-2 py-1 rounded-md bg-[#161c28] hover:bg-[#1e2636] border border-[#283246] text-sky-300 text-[11.5px] transition-colors"
                  >
                    <BookOpen className="w-3.5 h-3.5" />
                    <span>Docs</span>
                  </button>
                )}
              </div>
            </section>

            {/* Compatibility Notice */}
            {inspection.compat && (
              <section className="p-2.5 rounded-lg bg-amber-500/10 border border-amber-500/30 space-y-1">
                <div className="flex items-center gap-1.5 text-[11px] font-semibold text-amber-300">
                  <AlertTriangle className="w-3.5 h-3.5 shrink-0" />
                  <span>Compatibility: {inspection.compat.badge}</span>
                </div>
                <p className="text-[11.5px] text-amber-100/90 leading-relaxed">
                  {inspection.compat.note}
                </p>
              </section>
            )}

            {/* Documentation Summary */}
            {(inspection.classic_zone_desc || inspection.modern_doc_summary) && (
              <section className="space-y-1 pb-3 border-b border-[#1d2432]">
                <div className="text-[10.5px] font-semibold uppercase tracking-wider text-slate-500">
                  About This Element
                </div>
                <p className="text-[12px] text-slate-300 leading-relaxed">
                  {inspection.classic_zone_desc || inspection.modern_doc_summary}
                </p>
              </section>
            )}

            {/* Connected Bitmaps / Zones */}
            {inspection.bitmaps.length > 0 && (
              <section className="space-y-1.5 pb-3 border-b border-[#1d2432]">
                <div className="text-[10.5px] font-semibold uppercase tracking-wider text-slate-500">
                  Connected Bitmaps ({inspection.bitmaps.length})
                </div>
                <div className="space-y-1">
                  {inspection.bitmaps.map((bm, i) => (
                    <button
                      key={`${bm.id}-${i}`}
                      type="button"
                      onClick={() => onPaintAsset(bm.file, bm.id)}
                      className="w-full text-left p-2 rounded-lg bg-[#0d1118] hover:bg-[#17202e] border border-[#21293a] hover:border-[#397a6d] transition-colors group"
                    >
                      <div className="flex items-center justify-between gap-2">
                        <span className="font-mono-code text-[11.5px] text-[#5ce0b8] truncate">
                          {bm.label}
                        </span>
                        <Paintbrush className="w-3 h-3 text-slate-500 group-hover:text-[#4ae3b5] shrink-0" />
                      </div>
                      <div className="text-[10.5px] font-mono-code text-slate-500 mt-0.5 truncate">
                        {bm.file} @ ({bm.x}, {bm.y}) {bm.w > 0 ? `${bm.w}×${bm.h}` : ""}
                      </div>
                    </button>
                  ))}
                </div>
              </section>
            )}

            {/* Connected MAKI Scripts */}
            {inspection.scripts.length > 0 && (
              <section className="space-y-1.5 pb-3 border-b border-[#1d2432]">
                <div className="text-[10.5px] font-semibold uppercase tracking-wider text-slate-500">
                  Connected Scripts ({inspection.scripts.length})
                </div>
                <div className="space-y-1">
                  {inspection.scripts.map((sc) => (
                    <button
                      key={sc}
                      type="button"
                      onClick={() => onJumpToCode(sc.replace(/\.maki$/i, ".m"))}
                      className="w-full text-left px-2 py-1.5 rounded-md bg-[#0d1118] hover:bg-[#17202e] border border-[#21293a] flex items-center gap-2 text-[11.5px] font-mono-code text-sky-300"
                    >
                      <FileCode className="w-3.5 h-3.5 shrink-0" />
                      <span className="truncate">{sc}</span>
                    </button>
                  ))}
                </div>
              </section>
            )}

            {/* Live Attributes / Parameters */}
            <section className="space-y-2">
              <div className="flex items-center justify-between">
                <span className="text-[10.5px] font-semibold uppercase tracking-wider text-slate-500">
                  Attributes ({inspection.node.attrs.length})
                </span>
                {!inspection.node.is_classic_part && (
                  <span className="text-[10px] text-[#4ae3b5] flex items-center gap-1">
                    <Sparkles className="w-2.5 h-2.5" /> Live editable
                  </span>
                )}
              </div>

              <div className="space-y-1.5">
                {inspection.node.attrs.map(([k, v]) => (
                  <div key={k} className="flex items-center gap-1.5">
                    <span
                      className="w-24 shrink-0 text-[11px] font-mono-code text-sky-300 truncate"
                      title={k}
                    >
                      {k}
                    </span>
                    {inspection.node.is_classic_part ? (
                      <span className="flex-1 text-[11.5px] font-mono-code text-slate-300 bg-[#0b0e14] border border-[#1f2636] rounded px-2 py-0.5 truncate select-text">
                        {v}
                      </span>
                    ) : (
                      <input
                        defaultValue={v}
                        key={`${inspection.node.obj_id}:${k}:${v}`}
                        onBlur={(e) => {
                          if (e.target.value !== v) {
                            onLiveSetParam(inspection.node.obj_id, k, e.target.value);
                          }
                        }}
                        onKeyDown={(e) => {
                          if (e.key === "Enter") {
                            onLiveSetParam(
                              inspection.node.obj_id,
                              k,
                              (e.target as HTMLInputElement).value
                            );
                          }
                        }}
                        className="flex-1 min-w-0 bg-[#0b0e14] border border-[#242c3c] focus:border-[#4ae3b5] rounded px-2 py-0.5 text-[11.5px] font-mono-code text-amber-200 outline-none"
                      />
                    )}
                  </div>
                ))}
              </div>

              {/* Live add/override attribute for Modern XML elements */}
              {!inspection.node.is_classic_part && (
                <form
                  onSubmit={(e) => {
                    e.preventDefault();
                    if (!newAttrKey.trim()) return;
                    onLiveSetParam(inspection.node.obj_id, newAttrKey.trim(), newAttrVal);
                    setNewAttrKey("");
                    setNewAttrVal("");
                  }}
                  className="pt-2 flex items-center gap-1"
                >
                  <input
                    value={newAttrKey}
                    onChange={(e) => setNewAttrKey(e.target.value)}
                    placeholder="attr (e.g. alpha)"
                    className="w-24 bg-[#0b0e14] border border-[#222a3a] focus:border-[#4ae3b5] rounded px-1.5 py-1 text-[11px] font-mono-code text-slate-200 outline-none"
                  />
                  <input
                    value={newAttrVal}
                    onChange={(e) => setNewAttrVal(e.target.value)}
                    placeholder="value"
                    className="flex-1 min-w-0 bg-[#0b0e14] border border-[#222a3a] focus:border-[#4ae3b5] rounded px-1.5 py-1 text-[11px] font-mono-code text-slate-200 outline-none"
                  />
                  <button
                    type="submit"
                    className="px-2 py-1 rounded bg-[#182936] hover:bg-[#203648] text-[11px] text-sky-300 border border-[#2b455b]"
                  >
                    Set
                  </button>
                </form>
              )}
            </section>
          </>
        )}
      </div>
    </div>
  );
};
