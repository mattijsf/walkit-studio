// SPDX-License-Identifier: GPL-3.0-or-later

import React, { useEffect, useState } from "react";
import { Copy, Palette, Plus, RotateCcw, Save, Trash2, X } from "lucide-react";
import type { StudioClient } from "../lib/engine";
import { copyToClipboard } from "../lib/session";
import type { GammaGroup, GammaSet, ProjectSummary } from "../types/studio";

interface ThemeEditorModalProps {
  open: boolean;
  onClose: () => void;
  client: StudioClient;
  onSummaryChange: (summary: ProjectSummary) => void;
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
  onNotify,
}) => {
  const [themes, setThemes] = useState<GammaSet[]>([]);
  const [themeId, setThemeId] = useState("Custom Theme");
  const [groups, setGroups] = useState<GammaGroup[]>(DEFAULT_GROUPS);
  const [newGroupId, setNewGroupId] = useState("");

  useEffect(() => {
    if (!open) return;
    const list = client.listGammaSets();
    setThemes(list);
    if (list.length > 0) {
      setThemeId(list[0].id);
      setGroups(list[0].groups.map((g) => ({ ...g })));
    } else {
      setThemeId("Custom Theme");
      setGroups(DEFAULT_GROUPS.map((g) => ({ ...g })));
    }
  }, [open, client]);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, onClose]);

  if (!open) return null;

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
    try {
      const next = client.upsertGammaSet(themeId.trim() || "Custom Theme", groups);
      onSummaryChange(next);
      setThemes(client.listGammaSets());
      onNotify(`Saved & applied color theme "${themeId}"`);
    } catch (e) {
      onNotify(`Failed to save color theme: ${String(e)}`);
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 bg-black/65 backdrop-blur-[2px] flex items-center justify-center p-4"
      onClick={onClose}
    >
      <div
        className="w-full max-w-2xl max-h-[84vh] bg-[#131822] border border-[#2d374c] rounded-2xl shadow-2xl flex flex-col overflow-hidden"
        onClick={(e) => e.stopPropagation()}
      >
        {/* Header */}
        <div className="px-4 py-3 border-b border-[#222a3a] flex items-center justify-between shrink-0">
          <div className="flex items-center gap-2">
            <Palette className="w-4 h-4 text-amber-300" />
            <h2 className="text-[14px] font-semibold text-slate-100">
              Color Theme (&lt;gammaset&gt;) Editor
            </h2>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close color theme editor"
            title="Close (Esc)"
            className="p-1 rounded hover:bg-[#1e2636] text-slate-400 hover:text-white"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* Existing Themes + Name + Actions */}
        <div className="px-4 py-3 border-b border-[#1e2534] bg-[#0f131b] space-y-2.5 shrink-0">
          <div className="flex flex-wrap items-center gap-1.5">
            <span className="text-[11px] uppercase tracking-wider font-semibold text-slate-500 mr-1">
              Themes:
            </span>
            {themes.map((t) => (
              <button
                key={t.id}
                type="button"
                onClick={() => {
                  setThemeId(t.id);
                  setGroups(t.groups.map((g) => ({ ...g })));
                }}
                className={`px-2.5 py-1 rounded-md text-[11.5px] border transition-colors ${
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
                setThemeId(`Theme ${themes.length + 1}`);
                setGroups(DEFAULT_GROUPS.map((g) => ({ ...g })));
              }}
              className="flex items-center gap-1 px-2 py-1 rounded-md text-[11.5px] bg-[#161e2b] text-sky-300 border border-[#283c54] hover:bg-[#1c2838]"
            >
              <Plus className="w-3 h-3" />
              <span>New Theme</span>
            </button>
          </div>

          <div className="flex flex-wrap items-center gap-2">
            <input
              value={themeId}
              onChange={(e) => setThemeId(e.target.value)}
              placeholder="Theme id..."
              className="flex-1 min-w-[180px] bg-[#0b0e14] border border-[#283246] focus:border-[#4ae3b5] rounded-md px-2.5 py-1.5 text-[12.5px] text-slate-100 outline-none"
            />
            <button
              type="button"
              onClick={handleSave}
              className="flex items-center gap-1.5 px-3 py-1.5 rounded-md bg-[#1a433b] hover:bg-[#22584d] border border-[#368875] text-[#e6fff7] text-[12px] font-medium"
            >
              <Save className="w-3.5 h-3.5" />
              <span>Save &amp; Apply</span>
            </button>
            <button
              type="button"
              onClick={async () => {
                await copyToClipboard(generateXml());
                onNotify("Copied <gammaset> XML");
              }}
              className="flex items-center gap-1.5 px-2.5 py-1.5 rounded-md bg-[#182030] hover:bg-[#222c40] border border-[#2d384f] text-slate-200 text-[12px]"
            >
              <Copy className="w-3.5 h-3.5" />
              <span>Copy XML</span>
            </button>
          </div>
        </div>

        {/* Scrollable Gamma Groups */}
        <div className="flex-1 overflow-y-auto p-4 space-y-2.5">
          {groups.map((g, idx) => (
            <div
              key={`${g.id}-${idx}`}
              className="bg-[#0e121a] border border-[#222a3a] rounded-xl p-3 space-y-2"
            >
              <div className="flex items-center gap-2">
                <span className="font-semibold text-[12.5px] text-[#5ce0b8]">{g.id}</span>
                <label className="ml-auto flex items-center gap-1.5 text-[11.5px] text-slate-400 cursor-pointer">
                  <input
                    type="checkbox"
                    checked={g.gray}
                    onChange={(e) =>
                      setGroups((prev) =>
                        prev.map((x, i) => (i === idx ? { ...x, gray: e.target.checked } : x))
                      )
                    }
                    className="accent-[#4ae3b5]"
                  />
                  <span>Grayscale</span>
                </label>
                <button
                  type="button"
                  onClick={() =>
                    setGroups((prev) =>
                      prev.map((x, i) =>
                        i === idx ? { ...x, red: 0, green: 0, blue: 0, gray: false } : x
                      )
                    )
                  }
                  title="Reset channel shifts"
                  className="p-1 rounded hover:bg-[#1d2535] text-slate-400 hover:text-white"
                >
                  <RotateCcw className="w-3.5 h-3.5" />
                </button>
                <button
                  type="button"
                  onClick={() => setGroups((prev) => prev.filter((_, i) => i !== idx))}
                  title="Remove group"
                  className="p-1 rounded hover:bg-rose-500/20 text-slate-500 hover:text-rose-300"
                >
                  <Trash2 className="w-3.5 h-3.5" />
                </button>
              </div>

              {(
                [
                  { label: "R", key: "red" as const, cls: "text-rose-400 accent-rose-400" },
                  { label: "G", key: "green" as const, cls: "text-emerald-400 accent-emerald-400" },
                  { label: "B", key: "blue" as const, cls: "text-sky-400 accent-sky-400" },
                ] as const
              ).map((ch) => (
                <div key={ch.key} className="flex items-center gap-2.5">
                  <span className={`w-4 font-mono-code font-semibold text-[11.5px] ${ch.cls}`}>
                    {ch.label}
                  </span>
                  <input
                    type="range"
                    min={-4096}
                    max={4096}
                    step={32}
                    value={g[ch.key]}
                    onChange={(e) =>
                      setGroups((prev) =>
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
                    value={g[ch.key]}
                    onChange={(e) =>
                      setGroups((prev) =>
                        prev.map((x, i) =>
                          i === idx ? { ...x, [ch.key]: Number(e.target.value) } : x
                        )
                      )
                    }
                    className="w-20 bg-[#141923] border border-[#283246] rounded px-2 py-0.5 text-[11.5px] font-mono-code text-slate-200 outline-none text-right"
                  />
                </div>
              ))}
            </div>
          ))}
        </div>

        {/* Footer: Add Group */}
        <form
          onSubmit={(e) => {
            e.preventDefault();
            const id = newGroupId.trim();
            if (!id) return;
            setGroups((prev) => [...prev, { id, red: 0, green: 0, blue: 0, gray: false }]);
            setNewGroupId("");
          }}
          className="px-4 py-2.5 border-t border-[#222a3a] bg-[#0f131b] flex items-center gap-2 shrink-0"
        >
          <input
            value={newGroupId}
            onChange={(e) => setNewGroupId(e.target.value)}
            placeholder="New gammagroup id (e.g. Sliders, Text)..."
            className="flex-1 bg-[#0b0e14] border border-[#283246] focus:border-[#4ae3b5] rounded-md px-2.5 py-1 text-[12px] text-slate-200 outline-none"
          />
          <button
            type="submit"
            className="flex items-center gap-1 px-3 py-1 rounded-md bg-[#1a2434] hover:bg-[#233045] border border-[#324056] text-[12px] text-slate-200"
          >
            <Plus className="w-3.5 h-3.5" />
            <span>Add Group</span>
          </button>
        </form>
      </div>
    </div>
  );
};
