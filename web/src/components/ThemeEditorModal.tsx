// SPDX-License-Identifier: GPL-3.0-or-later

import React, { useCallback, useEffect, useMemo, useRef, useState } from "react";
import {
  Copy,
  Eye,
  EyeOff,
  Info,
  Palette,
  Plus,
  RotateCcw,
  Save,
  Sparkles,
  Trash2,
  X,
} from "lucide-react";
import type { StudioClient } from "../lib/engine";
import { copyToClipboard } from "../lib/session";
import type { GammaGroup, GammaSet, ProjectSummary } from "../types/studio";

interface ThemeEditorModalProps {
  open: boolean;
  onClose: () => void;
  client: StudioClient;
  onSummaryChange: (summary: ProjectSummary) => void;
  onLivePreviewTick: () => void;
  onNotify: (msg: string) => void;
}

const DEFAULT_GROUPS: GammaGroup[] = [
  { id: "Background", red: 0, green: 0, blue: 0, gray: false },
  { id: "Display", red: 0, green: 0, blue: 0, gray: false },
  { id: "Buttons", red: 0, green: 0, blue: 0, gray: false },
];

export const ThemeEditorModal: React.FC<ThemeEditorModalProps> = ({
  open,
  onClose,
  client,
  onSummaryChange,
  onLivePreviewTick,
  onNotify,
}) => {
  const [themes, setThemes] = useState<GammaSet[]>([]);
  const [usage, setUsage] = useState<Record<string, number>>({});
  const [themeId, setThemeId] = useState("Custom Theme");
  const [groups, setGroups] = useState<GammaGroup[]>(DEFAULT_GROUPS);
  const [newGroupId, setNewGroupId] = useState("");
  const [livePreview, setLivePreview] = useState(true);
  const [hasUnsavedPreview, setHasUnsavedPreview] = useState(false);

  const previewTimerRef = useRef<number | null>(null);
  const callbacksRef = useRef({ onClose, onSummaryChange, onLivePreviewTick, onNotify });
  callbacksRef.current = { onClose, onSummaryChange, onLivePreviewTick, onNotify };

  const usageLookup = useMemo(() => {
    const map = new Map<string, number>();
    for (const [k, v] of Object.entries(usage)) {
      map.set(k.toLowerCase(), (map.get(k.toLowerCase()) ?? 0) + v);
    }
    return map;
  }, [usage]);

  const totalTaggedElements = useMemo(
    () => Object.values(usage).reduce((acc, n) => acc + n, 0),
    [usage]
  );

  const buildDefaultGroupsFromUsage = useCallback((u: Record<string, number>): GammaGroup[] => {
    const keys = Object.keys(u);
    if (keys.length > 0) {
      return keys.map((id) => ({ id, red: 0, green: 0, blue: 0, gray: false }));
    }
    return DEFAULT_GROUPS.map((g) => ({ ...g }));
  }, []);

  // Load current themes & gammagroup usage whenever the drawer opens
  useEffect(() => {
    if (!open) return;
    const list = client.listGammaSets();
    const u = client.gammaGroupUsage();
    setThemes(list);
    setUsage(u);
    setLivePreview(true);
    setHasUnsavedPreview(false);
    if (list.length > 0) {
      setThemeId(list[0].id);
      setGroups(list[0].groups.map((g) => ({ ...g })));
    } else {
      setThemeId("Custom Theme");
      setGroups(buildDefaultGroupsFromUsage(u));
    }
  }, [open, client, buildDefaultGroupsFromUsage]);

  const schedulePreview = useCallback(
    (nextGroups: GammaGroup[]) => {
      if (!livePreview) return;
      if (previewTimerRef.current !== null) {
        window.clearTimeout(previewTimerRef.current);
      }
      previewTimerRef.current = window.setTimeout(() => {
        previewTimerRef.current = null;
        try {
          client.previewGammaSet(nextGroups);
          setHasUnsavedPreview(true);
          callbacksRef.current.onLivePreviewTick();
        } catch {
          // Ignore transient preview errors while typing
        }
      }, 24);
    },
    [client, livePreview]
  );

  const cancelPendingPreviewTimer = () => {
    if (previewTimerRef.current !== null) {
      window.clearTimeout(previewTimerRef.current);
      previewTimerRef.current = null;
    }
  };

  const handleClose = useCallback(() => {
    cancelPendingPreviewTimer();
    const restored = client.clearGammaPreview();
    setHasUnsavedPreview(false);
    callbacksRef.current.onSummaryChange(restored);
    callbacksRef.current.onLivePreviewTick();
    callbacksRef.current.onClose();
  }, [client]);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") handleClose();
    };
    window.addEventListener("keydown", onKey);
    return () => {
      window.removeEventListener("keydown", onKey);
      cancelPendingPreviewTimer();
    };
  }, [open, handleClose]);

  if (!open) return null;

  const updateGroupsAndPreview = (updater: (prev: GammaGroup[]) => GammaGroup[]) => {
    setGroups((prev) => {
      const next = updater(prev);
      schedulePreview(next);
      return next;
    });
  };

  const toggleLivePreview = () => {
    const nextEnabled = !livePreview;
    setLivePreview(nextEnabled);
    cancelPendingPreviewTimer();
    if (nextEnabled) {
      try {
        client.previewGammaSet(groups);
        setHasUnsavedPreview(true);
        onLivePreviewTick();
      } catch {
        // Ignore
      }
    } else {
      const restored = client.clearGammaPreview();
      setHasUnsavedPreview(false);
      onSummaryChange(restored);
      onLivePreviewTick();
    }
  };

  const generateXml = () => {
    const inner = groups
      .map(
        (g) =>
          `  <gammagroup id="${g.id}" value="${g.red},${g.green},${g.blue}" gray="${g.gray ? 1 : 0}" />`
      )
      .join("\n");
    return `<gammaset id="${themeId}">\n${inner}\n</gammaset>`;
  };

  const handleSave = () => {
    cancelPendingPreviewTimer();
    try {
      const cleanName = themeId.trim() || "Custom Theme";
      const next = client.upsertGammaSet(cleanName, groups);
      setHasUnsavedPreview(false);
      onSummaryChange(next);
      onLivePreviewTick();
      setThemes(client.listGammaSets());
      setUsage(client.gammaGroupUsage());
      onNotify(`Saved & applied color theme "${cleanName}"`);
    } catch (e) {
      onNotify(`Failed to save color theme: ${String(e)}`);
    }
  };

  const handleTagUntaggedBitmaps = () => {
    const targetGroup = groups[0]?.id || "Background";
    const res = client.assignDefaultGammaGroup(targetGroup);
    if (res.count > 0) {
      onSummaryChange(res.summary);
      const nextUsage = client.gammaGroupUsage();
      setUsage(nextUsage);
      if (livePreview) {
        try {
          client.previewGammaSet(groups);
          setHasUnsavedPreview(true);
        } catch {
          // Ignore
        }
      }
      onLivePreviewTick();
      onNotify(`Tagged ${res.count} bitmaps with gammagroup="${targetGroup}"`);
    } else {
      onNotify("No untagged <bitmap> elements found");
    }
  };

  return (
    <aside
      aria-label="Color Theme Editor"
      className="fixed top-11 bottom-6 right-0 z-40 w-[410px] max-w-[94vw] bg-[#131822]/98 border-l border-[#2d374c] shadow-2xl flex flex-col overflow-hidden backdrop-blur-sm"
    >
      {/* Header */}
      <div className="px-3.5 py-2.5 border-b border-[#222a3a] flex items-center justify-between gap-2 shrink-0 bg-[#10151e]">
        <div className="flex items-center gap-2 min-w-0">
          <Palette className="w-4 h-4 text-amber-300 shrink-0" />
          <h2 className="text-[13px] font-semibold text-slate-100 truncate">
            Color Theme (&lt;gammaset&gt;)
          </h2>
        </div>
        <div className="flex items-center gap-1.5 shrink-0">
          <button
            type="button"
            onClick={toggleLivePreview}
            title={
              livePreview
                ? "Live preview on player is ON (click to compare original)"
                : "Live preview is OFF (click to preview sliders live)"
            }
            className={`flex items-center gap-1 px-2 py-0.5 rounded-md text-[11px] border transition-colors ${
              livePreview
                ? "bg-teal-500/15 text-[#5ce0b8] border-teal-500/40"
                : "bg-[#171d29] text-slate-400 border-[#283246] hover:text-slate-200"
            }`}
          >
            {livePreview ? <Eye className="w-3 h-3" /> : <EyeOff className="w-3 h-3" />}
            <span>Live</span>
          </button>
          <button
            type="button"
            onClick={handleClose}
            aria-label="Close color theme editor"
            title={
              hasUnsavedPreview
                ? "Close and revert unsaved preview (Esc)"
                : "Close (Esc)"
            }
            className="p-1 rounded hover:bg-[#1e2636] text-slate-400 hover:text-white"
          >
            <X className="w-4 h-4" />
          </button>
        </div>
      </div>

      {/* Existing Themes + Name + Actions */}
      <div className="px-3.5 py-2.5 border-b border-[#1e2534] bg-[#0f131b] space-y-2 shrink-0">
        <div className="flex flex-wrap items-center gap-1.5">
          <span className="text-[10.5px] uppercase tracking-wider font-semibold text-slate-500 mr-0.5">
            Themes:
          </span>
          {themes.map((t) => (
            <button
              key={t.id}
              type="button"
              onClick={() => {
                setThemeId(t.id);
                const nextGroups = t.groups.map((g) => ({ ...g }));
                setGroups(nextGroups);
                schedulePreview(nextGroups);
              }}
              className={`px-2 py-0.5 rounded-md text-[11px] border transition-colors ${
                t.id === themeId
                  ? "bg-[#1a3a35] text-[#6bf0c6] border-[#347a6c]"
                  : "bg-[#151b26] text-slate-300 border-[#263044] hover:bg-[#1d2534]"
              }`}
            >
              {t.id}
            </button>
          ))}
          <button
            type="button"
            onClick={() => {
              const nextGroups = buildDefaultGroupsFromUsage(usage);
              setThemeId(`Theme ${themes.length + 1}`);
              setGroups(nextGroups);
              schedulePreview(nextGroups);
            }}
            className="flex items-center gap-1 px-2 py-0.5 rounded-md text-[11px] bg-[#161e2b] text-sky-300 border border-[#283c54] hover:bg-[#1c2838]"
          >
            <Plus className="w-3 h-3" />
            <span>New</span>
          </button>
        </div>

        <div className="flex items-center gap-1.5">
          <input
            value={themeId}
            onChange={(e) => setThemeId(e.target.value)}
            placeholder="Theme id..."
            className="flex-1 min-w-0 bg-[#0b0e14] border border-[#283246] focus:border-[#4ae3b5] rounded-md px-2 py-1 text-[12px] text-slate-100 outline-none"
          />
          <button
            type="button"
            onClick={handleSave}
            className="flex items-center gap-1 px-2.5 py-1 rounded-md bg-[#1a433b] hover:bg-[#22584d] border border-[#368875] text-[#e6fff7] text-[11.5px] font-medium shrink-0"
          >
            <Save className="w-3.5 h-3.5" />
            <span>Save</span>
          </button>
          <button
            type="button"
            onClick={async () => {
              await copyToClipboard(generateXml());
              onNotify("Copied <gammaset> XML");
            }}
            title="Copy <gammaset> XML snippet"
            className="flex items-center gap-1 px-2 py-1 rounded-md bg-[#182030] hover:bg-[#222c40] border border-[#2d384f] text-slate-200 text-[11.5px] shrink-0"
          >
            <Copy className="w-3.5 h-3.5" />
            <span>XML</span>
          </button>
        </div>
      </div>

      {/* Warning banner if the skin has no gammagroup attributes at all */}
      {totalTaggedElements === 0 && (
        <div className="mx-3.5 mt-3 p-2.5 rounded-lg bg-amber-500/10 border border-amber-500/35 text-[11.5px] text-amber-200 space-y-2 shrink-0">
          <div className="flex items-start gap-2">
            <Info className="w-3.5 h-3.5 text-amber-300 shrink-0 mt-0.5" />
            <div className="leading-snug">
              No <code className="font-mono-code text-amber-100">&lt;bitmap&gt;</code> or{" "}
              <code className="font-mono-code text-amber-100">&lt;color&gt;</code> in this skin
              declares a <code className="font-mono-code text-amber-100">gammagroup</code> yet, so
              sliders will not tint the player until assets are tagged.
            </div>
          </div>
          <button
            type="button"
            onClick={handleTagUntaggedBitmaps}
            className="w-full flex items-center justify-center gap-1.5 px-2.5 py-1.5 rounded-md bg-amber-500/20 hover:bg-amber-500/30 border border-amber-400/40 text-amber-100 text-[11.5px] font-medium transition-colors"
          >
            <Sparkles className="w-3.5 h-3.5" />
            <span>Tag all bitmaps with "{groups[0]?.id || "Background"}"</span>
          </button>
        </div>
      )}

      {/* Scrollable Gamma Groups */}
      <div className="flex-1 overflow-y-auto p-3.5 space-y-2.5">
        {groups.map((g, idx) => {
          const hitCount = usageLookup.get(g.id.toLowerCase()) ?? 0;
          return (
            <div
              key={`${g.id}-${idx}`}
              className="bg-[#0e121a] border border-[#222a3a] rounded-xl p-2.5 space-y-2"
            >
              <div className="flex items-center gap-1.5">
                <span className="font-semibold text-[12px] text-[#5ce0b8] truncate">
                  {g.id}
                </span>
                <span
                  className={`px-1.5 py-0 rounded text-[10px] font-mono-code shrink-0 ${
                    hitCount > 0
                      ? "bg-teal-500/15 text-teal-300 border border-teal-500/30"
                      : "bg-slate-800 text-slate-500 border border-slate-700"
                  }`}
                  title={
                    hitCount > 0
                      ? `${hitCount} bitmap/color elements in XML use gammagroup="${g.id}"`
                      : `No XML <bitmap> or <color> uses gammagroup="${g.id}"`
                  }
                >
                  {hitCount > 0 ? `${hitCount} used` : "unused"}
                </span>
                <label className="ml-auto flex items-center gap-1 text-[11px] text-slate-400 cursor-pointer shrink-0">
                  <input
                    type="checkbox"
                    checked={g.gray}
                    onChange={(e) =>
                      updateGroupsAndPreview((prev) =>
                        prev.map((x, i) => (i === idx ? { ...x, gray: e.target.checked } : x))
                      )
                    }
                    className="accent-[#4ae3b5]"
                  />
                  <span>Gray</span>
                </label>
                <button
                  type="button"
                  onClick={() =>
                    updateGroupsAndPreview((prev) =>
                      prev.map((x, i) =>
                        i === idx ? { ...x, red: 0, green: 0, blue: 0, gray: false } : x
                      )
                    )
                  }
                  title="Reset channel shifts"
                  className="p-1 rounded hover:bg-[#1d2535] text-slate-400 hover:text-white"
                >
                  <RotateCcw className="w-3 h-3" />
                </button>
                <button
                  type="button"
                  onClick={() =>
                    updateGroupsAndPreview((prev) => prev.filter((_, i) => i !== idx))
                  }
                  title="Remove group"
                  className="p-1 rounded hover:bg-rose-500/20 text-slate-500 hover:text-rose-300"
                >
                  <Trash2 className="w-3 h-3" />
                </button>
              </div>

              {(
                [
                  { label: "R", key: "red" as const, cls: "text-rose-400 accent-rose-400" },
                  { label: "G", key: "green" as const, cls: "text-emerald-400 accent-emerald-400" },
                  { label: "B", key: "blue" as const, cls: "text-sky-400 accent-sky-400" },
                ] as const
              ).map((ch) => (
                <div key={ch.key} className="flex items-center gap-2">
                  <span className={`w-3.5 font-mono-code font-semibold text-[11px] ${ch.cls}`}>
                    {ch.label}
                  </span>
                  <input
                    type="range"
                    min={-4096}
                    max={4096}
                    step={32}
                    value={g[ch.key]}
                    onChange={(e) =>
                      updateGroupsAndPreview((prev) =>
                        prev.map((x, i) =>
                          i === idx ? { ...x, [ch.key]: Number(e.target.value) } : x
                        )
                      )
                    }
                    className={`flex-1 ${ch.cls}`}
                  />
                  <input
                    type="number"
                    min={-4096}
                    max={4096}
                    step={32}
                    value={g[ch.key]}
                    onChange={(e) => {
                      const val = Number(e.target.value);
                      if (Number.isNaN(val)) return;
                      const clamped = Math.max(-4096, Math.min(4096, val));
                      updateGroupsAndPreview((prev) =>
                        prev.map((x, i) => (i === idx ? { ...x, [ch.key]: clamped } : x))
                      );
                    }}
                    className="w-[74px] bg-[#141923] border border-[#283246] focus:border-[#4ae3b5] rounded px-1.5 py-0.5 text-[11px] font-mono-code tabular-nums text-slate-200 outline-none text-right"
                  />
                </div>
              ))}
            </div>
          );
        })}
      </div>

      {/* Footer: Add Group */}
      <form
        onSubmit={(e) => {
          e.preventDefault();
          const id = newGroupId.trim();
          if (!id) return;
          updateGroupsAndPreview((prev) => [
            ...prev,
            { id, red: 0, green: 0, blue: 0, gray: false },
          ]);
          setNewGroupId("");
        }}
        className="px-3.5 py-2 border-t border-[#222a3a] bg-[#0f131b] flex items-center gap-1.5 shrink-0"
      >
        <input
          value={newGroupId}
          onChange={(e) => setNewGroupId(e.target.value)}
          placeholder="Add gammagroup id (e.g. Sliders, Text)..."
          className="flex-1 min-w-0 bg-[#0b0e14] border border-[#283246] focus:border-[#4ae3b5] rounded-md px-2 py-1 text-[11.5px] text-slate-200 outline-none"
        />
        <button
          type="submit"
          className="flex items-center gap-1 px-2.5 py-1 rounded-md bg-[#1a2434] hover:bg-[#233045] border border-[#324056] text-[11.5px] text-slate-200 shrink-0"
        >
          <Plus className="w-3.5 h-3.5" />
          <span>Add</span>
        </button>
      </form>
    </aside>
  );
};
