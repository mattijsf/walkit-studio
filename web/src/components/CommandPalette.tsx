// SPDX-License-Identifier: GPL-3.0-or-later

import React, { useEffect, useMemo, useRef, useState } from "react";
import {
  BookOpen,
  Bug,
  Code2,
  Download,
  FileCode,
  FileImage,
  FileText,
  Layers,
  MousePointer2,
  Paintbrush,
  Palette,
  Search,
  Sparkles,
} from "lucide-react";
import { REMOTE_TEMPLATES } from "../lib/remoteTemplates";
import type { ProjectSummary, StudioMode, TemplateEntry } from "../types/studio";

export interface PaletteCommand {
  id: string;
  label: string;
  sublabel?: string;
  group: string;
  icon: React.ReactNode;
  run: () => void;
}

interface CommandPaletteProps {
  open: boolean;
  onClose: () => void;
  summary: ProjectSummary;
  templates: TemplateEntry[];
  onOpenFile: (path: string) => void;
  onSelectTemplate: (id: string) => void;
  onModeChange: (mode: StudioMode) => void;
  onExport: () => void;
  onOpenThemeEditor: () => void;
  onOpenDocs: () => void;
}

export const CommandPalette: React.FC<CommandPaletteProps> = ({
  open,
  onClose,
  summary,
  templates,
  onOpenFile,
  onSelectTemplate,
  onModeChange,
  onExport,
  onOpenThemeEditor,
  onOpenDocs,
}) => {
  const [query, setQuery] = useState("");
  const [selectedIdx, setSelectedIdx] = useState(0);
  const inputRef = useRef<HTMLInputElement>(null);

  useEffect(() => {
    if (open) {
      setQuery("");
      setSelectedIdx(0);
      setTimeout(() => inputRef.current?.focus(), 10);
    }
  }, [open]);

  const commands = useMemo<PaletteCommand[]>(() => {
    const list: PaletteCommand[] = [
      {
        id: "mode:stage",
        label: "Switch to Stage (Live Preview & Inspector)",
        group: "Workspaces",
        icon: <Layers className="w-4 h-4 text-[#4ae3b5]" />,
        run: () => onModeChange("stage"),
      },
      {
        id: "mode:paint",
        label: "Switch to Paint (Pixel & Sprite Studio)",
        group: "Workspaces",
        icon: <Paintbrush className="w-4 h-4 text-sky-400" />,
        run: () => onModeChange("paint"),
      },
      {
        id: "mode:code",
        label: "Switch to Code (XML / MAKI / Config IDE)",
        group: "Workspaces",
        icon: <Code2 className="w-4 h-4 text-amber-300" />,
        run: () => onModeChange("code"),
      },
      {
        id: "mode:debug",
        label: "Switch to Debug (Validator, Draw List, MAKI)",
        group: "Workspaces",
        icon: <Bug className="w-4 h-4 text-rose-400" />,
        run: () => onModeChange("debug"),
      },
      {
        id: "act:export",
        label: `Export ${summary.export_filename}`,
        group: "Actions",
        icon: <Download className="w-4 h-4 text-[#4ae3b5]" />,
        run: onExport,
      },
      {
        id: "act:docs",
        label: "Open XML, MAKI & Classic Sprite Reference",
        group: "Actions",
        icon: <BookOpen className="w-4 h-4 text-sky-300" />,
        run: onOpenDocs,
      },
    ];

    if (!summary.is_classic) {
      list.push({
        id: "act:theme",
        label: "Open Color Theme (<gammaset>) Editor",
        group: "Actions",
        icon: <Palette className="w-4 h-4 text-amber-300" />,
        run: onOpenThemeEditor,
      });
    }

    for (const f of summary.files) {
      if (f.is_hi_dpi) continue;
      list.push({
        id: `file:${f.path}`,
        label: f.path,
        sublabel: f.has_hi_dpi ? `${f.kind} (1x + walkit @2x)` : f.kind,
        group: "Project Files",
        icon:
          f.kind === "image" ? (
            <FileImage className="w-4 h-4 text-sky-400" />
          ) : f.kind === "cursor" ? (
            <MousePointer2 className="w-4 h-4 text-violet-400" />
          ) : f.kind === "xml" || f.kind === "maki" ? (
            <FileCode className="w-4 h-4 text-teal-400" />
          ) : (
            <FileText className="w-4 h-4 text-slate-400" />
          ),
        run: () => onOpenFile(f.path),
      });
    }

    for (const t of templates) {
      list.push({
        id: `tpl:${t.id}`,
        label: `Template: ${t.label}`,
        group: "Templates",
        icon: <Sparkles className="w-4 h-4 text-amber-300" />,
        run: () => onSelectTemplate(t.id),
      });
    }

    for (const rt of REMOTE_TEMPLATES) {
      list.push({
        id: `tpl:${rt.id}`,
        label: `Template: ${rt.label}`,
        sublabel: "remote",
        group: "Templates",
        icon: <Sparkles className="w-4 h-4 text-[#4ae3b5]" />,
        run: () => onSelectTemplate(rt.id),
      });
    }

    return list;
  }, [summary, templates, onModeChange, onExport, onOpenDocs, onOpenThemeEditor, onOpenFile, onSelectTemplate]);

  const filtered = useMemo(() => {
    const q = query.trim().toLowerCase();
    if (!q) return commands.slice(0, 30);
    return commands
      .filter(
        (c) =>
          c.label.toLowerCase().includes(q) ||
          (c.sublabel && c.sublabel.toLowerCase().includes(q)) ||
          c.group.toLowerCase().includes(q)
      )
      .slice(0, 30);
  }, [commands, query]);

  useEffect(() => {
    setSelectedIdx(0);
  }, [query]);

  if (!open) return null;

  return (
    <div
      className="fixed inset-0 z-50 bg-black/60 backdrop-blur-[2px] flex items-start justify-center pt-[12vh] px-4"
      onClick={onClose}
    >
      <div
        className="w-full max-w-xl bg-[#131822] border border-[#2d374c] rounded-xl shadow-2xl overflow-hidden"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="flex items-center gap-2.5 px-3.5 py-2.5 border-b border-[#222a3a]">
          <Search className="w-4 h-4 text-[#4ae3b5] shrink-0" />
          <input
            ref={inputRef}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            onKeyDown={(e) => {
              if (e.key === "ArrowDown") {
                e.preventDefault();
                setSelectedIdx((i) => Math.min(filtered.length - 1, i + 1));
              } else if (e.key === "ArrowUp") {
                e.preventDefault();
                setSelectedIdx((i) => Math.max(0, i - 1));
              } else if (e.key === "Enter" && filtered[selectedIdx]) {
                e.preventDefault();
                filtered[selectedIdx].run();
                onClose();
              } else if (e.key === "Escape") {
                onClose();
              }
            }}
            placeholder="Jump to file, sprite sheet, template, or action..."
            className="flex-1 bg-transparent text-[13.5px] text-slate-100 placeholder:text-slate-500 outline-none"
          />
          <kbd className="text-[10.5px] font-mono-code px-1.5 py-0.5 rounded bg-[#0c0f15] border border-[#283142] text-slate-400">
            ESC
          </kbd>
        </div>

        <div className="max-h-[52vh] overflow-y-auto py-1.5">
          {filtered.length === 0 ? (
            <div className="py-8 text-center text-slate-500 text-[12.5px]">
              No matching files or actions.
            </div>
          ) : (
            filtered.map((cmd, idx) => (
              <button
                key={cmd.id}
                type="button"
                onMouseEnter={() => setSelectedIdx(idx)}
                onClick={() => {
                  cmd.run();
                  onClose();
                }}
                className={`w-full flex items-center gap-2.5 px-3.5 py-2 text-left transition-colors ${
                  idx === selectedIdx
                    ? "bg-[#1a3934] text-white"
                    : "text-slate-300 hover:bg-[#19202e]"
                }`}
              >
                {cmd.icon}
                <div className="min-w-0 flex-1">
                  <div className="text-[12.5px] font-medium truncate">{cmd.label}</div>
                  {cmd.sublabel && (
                    <div className="text-[11px] text-slate-400 truncate">{cmd.sublabel}</div>
                  )}
                </div>
                <span className="text-[10.5px] text-slate-500 font-mono-code shrink-0">
                  {cmd.group}
                </span>
              </button>
            ))
          )}
        </div>
      </div>
    </div>
  );
};
