// SPDX-License-Identifier: GPL-3.0-or-later

import React, { useEffect, useRef, useState } from "react";
import {
  Bug,
  ChevronDown,
  Code2,
  Command,
  Download,
  ExternalLink,
  FolderOpen,
  Globe,
  Layers,
  Paintbrush,
  Palette,
  Pause,
  Play,
  RefreshCw,
  SkipBack,
  SkipForward,
  Sliders,
  Sparkles,
  Square,
  Volume2,
} from "lucide-react";
import { ALT_KEY, MOD_KEY } from "../lib/session";
import { REMOTE_TEMPLATES } from "../lib/remoteTemplates";
import type { PlayerState, ProjectSummary, StudioMode, TemplateEntry } from "../types/studio";

interface TopBarProps {
  summary: ProjectSummary;
  mode: StudioMode;
  onModeChange: (mode: StudioMode) => void;
  templates: TemplateEntry[];
  onSelectTemplate: (id: string) => void;
  onOpenArchiveFile: () => void;
  onOpenUrl: () => void;
  onExport: () => void;
  onRebuild: () => void;
  onRenameProject: (name: string) => void;
  onOpenCommandPalette: () => void;
  onOpenThemeEditor: () => void;
  onOpenDocs: () => void;
  playerState: PlayerState;
  onUpdatePlayer: (patch: {
    status?: "playing" | "paused" | "stopped";
    volume?: number;
    pan?: number;
    shuffle?: boolean;
    repeat?: boolean;
    eqEnabled?: boolean;
    trackIndex?: number;
    trackTitle?: string;
  }) => void;
  appActive: boolean;
  onToggleAppActive: () => void;
}

const MODE_TABS: {
  id: StudioMode;
  label: string;
  shortcut: string;
  icon: React.ComponentType<{ className?: string }>;
  tip: string;
}[] = [
  {
    id: "stage",
    label: "Stage",
    shortcut: "1",
    icon: Layers,
    tip: `Infinite interactive live skin stage & visual element inspector (${ALT_KEY}+1)`,
  },
  {
    id: "paint",
    label: "Paint",
    shortcut: "2",
    icon: Paintbrush,
    tip: `Zone-aware pixel art & sprite sheet studio, 1x / walkit-only @2x, Region Maker & cursors (${ALT_KEY}+2)`,
  },
  {
    id: "code",
    label: "Code",
    shortcut: "3",
    icon: Code2,
    tip: `CodeMirror 6 IDE for XML, MAKI scripts, viscolor.txt, pledit.txt & region.txt (${ALT_KEY}+3)`,
  },
  {
    id: "debug",
    label: "Debug",
    shortcut: "4",
    icon: Bug,
    tip: `Validator, frame Draw List highlighter, MAKI bytecode disassembler & console (${ALT_KEY}+4)`,
  },
];

function formatMs(ms: number): string {
  const sec = Math.max(0, Math.floor(ms / 1000));
  const m = Math.floor(sec / 60);
  const s = sec % 60;
  return `${m}:${s.toString().padStart(2, "0")}`;
}

export const TopBar: React.FC<TopBarProps> = ({
  summary,
  mode,
  onModeChange,
  templates,
  onSelectTemplate,
  onOpenArchiveFile,
  onOpenUrl,
  onExport,
  onRebuild,
  onRenameProject,
  onOpenCommandPalette,
  onOpenThemeEditor,
  onOpenDocs,
  playerState,
  onUpdatePlayer,
  appActive,
  onToggleAppActive,
}) => {
  const [tplOpen, setTplOpen] = useState(false);
  const [simOpen, setSimOpen] = useState(false);
  const [editingName, setEditingName] = useState(false);
  const [draftName, setDraftName] = useState(summary.name);

  const tplRef = useRef<HTMLDivElement>(null);
  const simRef = useRef<HTMLDivElement>(null);

  useEffect(() => {
    setDraftName(summary.name);
  }, [summary.name]);

  useEffect(() => {
    const onDocClick = (e: MouseEvent) => {
      if (tplRef.current && !tplRef.current.contains(e.target as Node)) setTplOpen(false);
      if (simRef.current && !simRef.current.contains(e.target as Node)) setSimOpen(false);
    };
    window.addEventListener("mousedown", onDocClick);
    return () => window.removeEventListener("mousedown", onDocClick);
  }, []);

  const commitName = () => {
    setEditingName(false);
    const trimmed = draftName.trim();
    if (trimmed && trimmed !== summary.name) {
      onRenameProject(trimmed);
    } else {
      setDraftName(summary.name);
    }
  };

  const errorCount = summary.validation.filter((v) => v.severity === "error").length;
  const warnCount = summary.validation.filter((v) => v.severity === "warn").length;

  return (
    <header className="h-11 shrink-0 bg-[#11151d] border-b border-[#222938] px-1.5 sm:px-2.5 flex items-center gap-1.5 sm:gap-2 select-none z-30">
      {/* Brand + Editable Project Name */}
      <div className="hidden md:flex items-center gap-2 min-w-0">
        <div
          className="w-7 h-7 rounded-lg bg-[#161e29] border border-[#2d4a5a] flex items-center justify-center shrink-0 shadow-inner"
          title="walkit-studio"
        >
          <svg viewBox="0 0 24 24" className="w-5 h-5" aria-hidden="true">
            <rect x="2.5" y="2.5" width="19" height="9.5" rx="2" fill="#0b1018" />
            <rect x="4.5" y="7" width="1.7" height="3.6" rx="0.4" fill="#4ae3b5" />
            <rect x="7" y="4.8" width="1.7" height="5.8" rx="0.4" fill="#4ae3b5" />
            <rect x="9.5" y="3.8" width="1.7" height="6.8" rx="0.4" fill="#4ae3b5" />
            <rect x="12" y="6.1" width="1.7" height="4.5" rx="0.4" fill="#4ae3b5" />
            <rect
              x="14.8"
              y="4"
              width="5.2"
              height="6.4"
              rx="1"
              fill="rgba(251,191,36,0.18)"
              stroke="#fbbf24"
              strokeWidth="1.2"
            />
            <path
              d="M6.8 14.8 L4.6 17 L6.8 19.2 M10.2 14.8 L12.4 17 L10.2 19.2"
              stroke="#4ae3b5"
              strokeWidth="1.5"
              strokeLinecap="round"
              strokeLinejoin="round"
              fill="none"
            />
            <rect x="14.4" y="14.5" width="2.1" height="2.1" rx="0.5" fill="#4ae3b5" />
            <rect x="17.1" y="14.5" width="2.1" height="2.1" rx="0.5" fill="#38bdf8" />
            <rect x="19.8" y="14.5" width="2.1" height="2.1" rx="0.5" fill="#fbbf24" />
            <path
              d="M14.8 19.5 L21.2 17.8"
              stroke="#fbbf24"
              strokeWidth="1.6"
              strokeLinecap="round"
            />
          </svg>
        </div>

        <div className="flex items-center gap-1.5 min-w-0">
          <span className="font-semibold text-[13px] tracking-tight text-[#4ae3b5] hidden xl:inline">
            walkit-studio
          </span>
          <span className="text-[#334155] hidden xl:inline">/</span>
          {editingName ? (
            <input
              autoFocus
              value={draftName}
              onChange={(e) => setDraftName(e.target.value)}
              onBlur={commitName}
              onKeyDown={(e) => {
                if (e.key === "Enter") commitName();
                if (e.key === "Escape") {
                  setDraftName(summary.name);
                  setEditingName(false);
                }
              }}
              className="bg-[#0b0e14] border border-[#4ae3b5] rounded px-1.5 py-0.5 text-[12.5px] text-slate-100 outline-none w-40"
            />
          ) : (
            <button
              type="button"
              onClick={() => setEditingName(true)}
              title="Click to rename skin project"
              className="text-[12.5px] font-medium text-slate-200 hover:text-white hover:bg-[#1b2230] px-1.5 py-0.5 rounded truncate max-w-[165px] transition-colors"
            >
              {summary.name}
            </button>
          )}
          <span
            className={`text-[10px] font-mono-code font-semibold uppercase tracking-wide px-1.5 py-0.5 rounded border shrink-0 ${
              summary.is_classic
                ? "bg-amber-500/10 text-amber-300 border-amber-500/30"
                : "bg-teal-500/10 text-teal-300 border-teal-500/30"
            }`}
            title={
              summary.is_classic
                ? "Winamp Classic 2.x bitmap skin (.wsz)"
                : "Winamp Modern 5.x Wasabi XML + MAKI skin (.wal)"
            }
          >
            {summary.is_classic ? "Classic .wsz" : "Modern .wal"}
          </span>
        </div>
      </div>

      {/* Center Mode Switcher */}
      <nav
        className="md:mx-auto flex items-center bg-[#0b0e14] border border-[#222938] rounded-lg p-0.5 gap-0.5 shrink-0"
        aria-label="Workspace modes"
      >
        {MODE_TABS.map((tab) => {
          const Icon = tab.icon;
          const active = mode === tab.id;
          const badge =
            tab.id === "debug" && (errorCount > 0 || warnCount > 0)
              ? errorCount > 0
                ? { count: errorCount, cls: "bg-rose-500/25 text-rose-300" }
                : { count: warnCount, cls: "bg-amber-500/20 text-amber-300" }
              : null;
          return (
            <button
              key={tab.id}
              type="button"
              onClick={() => onModeChange(tab.id)}
              title={tab.tip}
              className={`flex items-center gap-1 sm:gap-1.5 px-1.5 sm:px-2.5 py-1 rounded-md text-[11px] sm:text-[12px] font-medium transition-all ${
                active
                  ? "bg-[#1a3330] text-[#5ce0b8] shadow-sm ring-1 ring-[#4ae3b5]/40"
                  : "text-slate-400 hover:text-slate-200 hover:bg-[#161c26]"
              }`}
            >
              <Icon className="w-3.5 h-3.5 shrink-0" />
              <span>{tab.label}</span>
              {badge && (
                <span
                  className={`text-[10px] font-mono-code px-1 rounded-full leading-tight ${badge.cls}`}
                >
                  {badge.count}
                </span>
              )}
            </button>
          );
        })}
      </nav>

      {/* Compact Player Transport + Simulator Popover */}
      <div className="relative hidden lg:flex items-center bg-[#0b0e14] border border-[#222938] rounded-lg px-1 py-0.5 gap-0.5" ref={simRef}>
        <button
          type="button"
          onClick={() =>
            onUpdatePlayer({
              trackIndex:
                (playerState.track_index - 1 + Math.max(1, playerState.tracks.length)) %
                Math.max(1, playerState.tracks.length),
            })
          }
          title="Previous simulated track"
          className="p-1 text-slate-400 hover:text-slate-100 rounded hover:bg-[#1a2130]"
        >
          <SkipBack className="w-3.5 h-3.5" />
        </button>
        <button
          type="button"
          onClick={() =>
            onUpdatePlayer({
              status: playerState.status === "playing" ? "paused" : "playing",
            })
          }
          title={playerState.status === "playing" ? "Pause playback simulation" : "Play simulation"}
          className={`p-1 rounded transition-colors ${
            playerState.status === "playing"
              ? "text-[#4ae3b5] bg-[#162d2a]"
              : "text-slate-300 hover:bg-[#1a2130]"
          }`}
        >
          {playerState.status === "playing" ? (
            <Pause className="w-3.5 h-3.5" />
          ) : (
            <Play className="w-3.5 h-3.5" />
          )}
        </button>
        <button
          type="button"
          onClick={() => onUpdatePlayer({ status: "stopped" })}
          title="Stop playback simulation"
          className="p-1 text-slate-400 hover:text-slate-100 rounded hover:bg-[#1a2130]"
        >
          <Square className="w-3 h-3" />
        </button>
        <button
          type="button"
          onClick={() =>
            onUpdatePlayer({
              trackIndex: (playerState.track_index + 1) % Math.max(1, playerState.tracks.length),
            })
          }
          title="Next simulated track"
          className="p-1 text-slate-400 hover:text-slate-100 rounded hover:bg-[#1a2130]"
        >
          <SkipForward className="w-3.5 h-3.5" />
        </button>
        <div className="w-px h-4 bg-[#222938] mx-0.5" />
        <button
          type="button"
          onClick={() => setSimOpen((v) => !v)}
          title="Open Audio & Window State Simulator (test active/inactive titlebars, volume, EQ, shuffle, track title)"
          className={`flex items-center gap-1.5 px-1.5 py-0.5 rounded text-[11px] font-mono-code transition-colors ${
            simOpen
              ? "bg-[#1b2434] text-[#4ae3b5]"
              : "text-slate-400 hover:text-slate-200 hover:bg-[#171d29]"
          }`}
        >
          <span>
            {formatMs(playerState.position_ms)} / {formatMs(playerState.length_ms)}
          </span>
          <Sliders className="w-3 h-3" />
        </button>

        {simOpen && (
          <div className="absolute right-0 top-full mt-1.5 w-80 bg-[#141923] border border-[#2c364b] rounded-xl shadow-2xl p-3.5 z-50 space-y-3">
            <div className="flex items-center justify-between">
              <span className="text-[12px] font-semibold text-slate-200">
                Player &amp; Window State Simulator
              </span>
              <span className="text-[10px] font-mono-code uppercase text-[#4ae3b5]">
                {playerState.status}
              </span>
            </div>

            <div className="space-y-1">
              <label className="text-[11px] text-slate-400">Simulated Track Title</label>
              <input
                type="text"
                value={playerState.track_title}
                onChange={(e) => onUpdatePlayer({ trackTitle: e.target.value })}
                className="w-full bg-[#0b0e14] border border-[#283142] focus:border-[#4ae3b5] rounded-md px-2 py-1 text-[12px] text-slate-100 outline-none"
              />
            </div>

            <div className="grid grid-cols-2 gap-2.5">
              <div className="space-y-1">
                <div className="flex items-center justify-between text-[11px] text-slate-400">
                  <span className="flex items-center gap-1">
                    <Volume2 className="w-3 h-3" /> Volume
                  </span>
                  <span className="font-mono-code text-slate-300">
                    {Math.round((playerState.volume / 255) * 100)}%
                  </span>
                </div>
                <input
                  type="range"
                  min={0}
                  max={255}
                  value={playerState.volume}
                  onChange={(e) => onUpdatePlayer({ volume: Number(e.target.value) })}
                  className="w-full accent-[#4ae3b5]"
                />
              </div>
              <div className="space-y-1">
                <div className="flex items-center justify-between text-[11px] text-slate-400">
                  <span>Balance</span>
                  <span className="font-mono-code text-slate-300">{playerState.pan}</span>
                </div>
                <input
                  type="range"
                  min={-127}
                  max={127}
                  value={playerState.pan}
                  onChange={(e) => onUpdatePlayer({ pan: Number(e.target.value) })}
                  className="w-full accent-[#4ae3b5]"
                />
              </div>
            </div>

            <div className="flex flex-wrap gap-1.5 pt-1">
              {[
                {
                  label: "Shuffle",
                  on: playerState.shuffle,
                  toggle: () => onUpdatePlayer({ shuffle: !playerState.shuffle }),
                },
                {
                  label: "Repeat",
                  on: playerState.repeat,
                  toggle: () => onUpdatePlayer({ repeat: !playerState.repeat }),
                },
                {
                  label: "EQ On",
                  on: playerState.eq_enabled,
                  toggle: () => onUpdatePlayer({ eqEnabled: !playerState.eq_enabled }),
                },
                {
                  label: appActive ? "Titlebar: Active" : "Titlebar: Inactive",
                  on: appActive,
                  toggle: onToggleAppActive,
                },
              ].map((b) => (
                <button
                  key={b.label}
                  type="button"
                  onClick={b.toggle}
                  className={`px-2 py-1 rounded-md text-[11px] font-medium border transition-colors ${
                    b.on
                      ? "bg-[#17332e] text-[#5ce0b8] border-[#326b60]"
                      : "bg-[#0e121a] text-slate-400 border-[#242d3d] hover:text-slate-200"
                  }`}
                >
                  {b.label}
                </button>
              ))}
            </div>
          </div>
        )}
      </div>

      {/* Right Actions */}
      <div className="ml-auto md:ml-0 flex items-center gap-1 shrink-0">
        {/* Command Palette Trigger */}
        <button
          type="button"
          onClick={onOpenCommandPalette}
          title={`Open Command Palette (${MOD_KEY}+K)`}
          className="hidden sm:flex items-center gap-1 px-2 py-1 rounded-md bg-[#0b0e14] border border-[#242c3c] hover:border-[#394861] text-slate-400 hover:text-slate-200 text-[11.5px] transition-colors"
        >
          <Command className="w-3 h-3" />
          <span className="font-mono-code text-[10.5px]">K</span>
        </button>

        {/* Templates Dropdown */}
        <div className="relative" ref={tplRef}>
          <button
            type="button"
            onClick={() => setTplOpen((v) => !v)}
            title="Start from a built-in Classic or Modern skin template"
            className="flex items-center gap-1 px-2 py-1 rounded-md bg-[#171c27] hover:bg-[#202736] border border-[#2a3345] text-slate-200 text-[12px] transition-colors"
          >
            <Sparkles className="w-3.5 h-3.5 text-[#4ae3b5]" />
            <span className="hidden md:inline">Templates</span>
            <ChevronDown className="w-3 h-3 text-slate-400" />
          </button>
          {tplOpen && (
            <div className="absolute right-0 top-full mt-1.5 w-64 bg-[#141923] border border-[#2c364b] rounded-xl shadow-2xl py-1.5 z-50">
              <div className="px-3 py-1 text-[10.5px] uppercase tracking-wider font-semibold text-slate-500">
                Starter Templates
              </div>
              {templates.map((t) => (
                <button
                  key={t.id}
                  type="button"
                  onClick={() => {
                    setTplOpen(false);
                    onSelectTemplate(t.id);
                  }}
                  className="w-full text-left px-3 py-1.5 text-[12.5px] text-slate-200 hover:bg-[#1e2636] hover:text-[#5ce0b8] transition-colors"
                >
                  {t.label}
                </button>
              ))}
              <div className="my-1.5 border-t border-[#222a3a]" />
              <div className="px-3 py-1 text-[10.5px] uppercase tracking-wider font-semibold text-slate-500 flex items-center justify-between">
                <span>Winamp Originals</span>
                <Globe className="w-3 h-3 text-slate-500" />
              </div>
              {REMOTE_TEMPLATES.map((t) => (
                <button
                  key={t.id}
                  type="button"
                  onClick={() => {
                    setTplOpen(false);
                    onSelectTemplate(t.id);
                  }}
                  title={`Fetch ${t.name} from remote archive`}
                  className="w-full text-left px-3 py-1.5 text-[12.5px] text-slate-200 hover:bg-[#1e2636] hover:text-[#5ce0b8] transition-colors flex items-center justify-between gap-2"
                >
                  <span className="truncate">{t.label}</span>
                </button>
              ))}
            </div>
          )}
        </div>

        {/* Open Archive File */}
        <button
          type="button"
          onClick={onOpenArchiveFile}
          title="Open a local .wsz or .wal skin archive (or drop it anywhere)"
          className="flex items-center gap-1 px-2 py-1 rounded-md bg-[#171c27] hover:bg-[#202736] border border-[#2a3345] text-slate-200 text-[12px] transition-colors"
        >
          <FolderOpen className="w-3.5 h-3.5 text-sky-400" />
          <span className="hidden xl:inline">Open</span>
        </button>

        {/* Open from URL */}
        <button
          type="button"
          onClick={onOpenUrl}
          title="Load a remote .wsz or .wal skin from a URL"
          className="p-1.5 rounded-md bg-[#171c27] hover:bg-[#202736] border border-[#2a3345] text-slate-300 hover:text-white transition-colors"
        >
          <Globe className="w-3.5 h-3.5" />
        </button>

        {/* Modern Color Theme Editor */}
        {!summary.is_classic && (
          <button
            type="button"
            onClick={onOpenThemeEditor}
            title="Open Color Theme (<gammaset>) Editor"
            className="p-1.5 rounded-md bg-[#171c27] hover:bg-[#202736] border border-[#2a3345] text-amber-300 hover:text-amber-200 transition-colors"
          >
            <Palette className="w-3.5 h-3.5" />
          </button>
        )}

        {/* Rebuild */}
        <button
          type="button"
          onClick={onRebuild}
          title={`Compile MAKI scripts and rebuild live skin (${MOD_KEY}+S)`}
          className="hidden sm:inline-flex p-1.5 rounded-md bg-[#171c27] hover:bg-[#202736] border border-[#2a3345] text-slate-300 hover:text-[#4ae3b5] transition-colors"
        >
          <RefreshCw className="w-3.5 h-3.5" />
        </button>

        {/* Export */}
        <button
          type="button"
          onClick={onExport}
          title={`Export ${summary.export_filename}`}
          className="flex items-center gap-1 sm:gap-1.5 px-2 sm:px-2.5 py-1 rounded-md bg-[#1c4b41] hover:bg-[#225d50] border border-[#3aa88b] text-[#e9fff8] text-[12px] font-medium shadow-sm transition-colors"
        >
          <Download className="w-3.5 h-3.5" />
          <span className="hidden sm:inline">Export {summary.is_classic ? ".wsz" : ".wal"}</span>
        </button>

        {/* Reference Modal + External Docs */}
        <button
          type="button"
          onClick={onOpenDocs}
          title="Open built-in XML, MAKI, Classic Sprite & Cursor Reference"
          className="px-2 py-1 rounded-md text-[12px] text-slate-300 hover:text-[#5ce0b8] hover:bg-[#19202e] transition-colors hidden sm:inline-flex items-center"
        >
          Ref
        </button>

        <a
          href="https://mattijsf.github.io/walkit/skinning/"
          target="_blank"
          rel="noopener noreferrer"
          title="Open the Walkit Skinning Workshop guide in a new tab"
          className="hidden sm:flex items-center gap-1 px-2 py-1 rounded-md text-[12px] text-[#5ce0b8] hover:bg-[#172826] border border-transparent hover:border-[#2a5950] transition-colors"
        >
          <span>Docs</span>
          <ExternalLink className="w-3 h-3" />
        </a>
      </div>
    </header>
  );
};
