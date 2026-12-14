// SPDX-License-Identifier: GPL-3.0-or-later

import React, { useEffect, useMemo, useState } from "react";
import {
  ChevronDown,
  ChevronRight,
  Code2,
  Eye,
  EyeOff,
  FileCode,
  FileImage,
  FileText,
  FolderTree,
  Lock,
  MousePointer2,
  Pencil,
  Plus,
  Redo2,
  Search,
  Sparkles,
  Trash2,
  Undo2,
  Upload,
  X,
} from "lucide-react";
import type { StudioClient } from "../lib/engine";
import { MOD_KEY, loadUiPrefs, patchUiPrefs } from "../lib/session";
import type {
  FileEntry,
  ProjectSummary,
  SearchHit,
  SpriteZone,
  TreeNode,
  WindowInfo,
} from "../types/studio";

interface FileExplorerProps {
  client: StudioClient;
  summary: ProjectSummary;
  activeFile: string;
  activeZoneId: string | null;
  onOpenFile: (path: string, line?: number) => void;
  onSelectSpriteZone: (path: string, zoneId: string, lockZone?: boolean) => void;
  onCreateFile: (path: string) => void;
  onRenameFile: (oldPath: string, newPath: string) => void;
  onDeleteFile: (path: string, includeHiDpi: boolean) => void;
  onUploadFiles: (files: FileList) => void;
  onUndoProject: () => void;
  onRedoProject: () => void;
  onSearchText: (needle: string) => SearchHit[];
  // Layers tab props
  windows: WindowInfo[];
  windowTrees: Record<number, TreeNode | null>;
  selectedObj: { windowId: number; objId: number } | null;
  hoveredObj: { windowId: number; objId: number } | null;
  onSelectLayer: (windowId: number, objId: number) => void;
  onHoverLayer: (hit: { windowId: number; objId: number } | null) => void;
}

function formatBytes(b: number): string {
  if (b < 1024) return `${b} B`;
  if (b < 1024 * 1024) return `${(b / 1024).toFixed(1)} KB`;
  return `${(b / (1024 * 1024)).toFixed(2)} MB`;
}

function fileIcon(kind: FileEntry["kind"]) {
  switch (kind) {
    case "xml":
    case "maki":
      return <FileCode className="w-3.5 h-3.5 text-teal-400 shrink-0" />;
    case "config":
      return <Code2 className="w-3.5 h-3.5 text-amber-300 shrink-0" />;
    case "image":
      return <FileImage className="w-3.5 h-3.5 text-sky-400 shrink-0" />;
    case "cursor":
      return <MousePointer2 className="w-3.5 h-3.5 text-violet-400 shrink-0" />;
    default:
      return <FileText className="w-3.5 h-3.5 text-slate-400 shrink-0" />;
  }
}

export const FileExplorer: React.FC<FileExplorerProps> = ({
  client,
  summary,
  activeFile,
  activeZoneId,
  onOpenFile,
  onSelectSpriteZone,
  onCreateFile,
  onRenameFile,
  onDeleteFile,
  onUploadFiles,
  onUndoProject,
  onRedoProject,
  onSearchText,
  windows,
  windowTrees,
  selectedObj,
  hoveredObj,
  onSelectLayer,
  onHoverLayer,
}) => {
  const [tab, setTab] = useState<"files" | "layers">(
    () => loadUiPrefs().explorerTab || "files"
  );
  const [filter, setFilter] = useState("");
  const [searchMode, setSearchMode] = useState<"name" | "content">(
    () => loadUiPrefs().explorerSearchMode || "name"
  );

  useEffect(() => {
    patchUiPrefs({ explorerTab: tab, explorerSearchMode: searchMode });
  }, [tab, searchMode]);
  const [newFileInput, setNewFileInput] = useState("");
  const [addingFile, setAddingFile] = useState(false);
  const [renamingPath, setRenamingPath] = useState<string | null>(null);
  const [renameDraft, setRenameDraft] = useState("");
  const [collapsedGroups, setCollapsedGroups] = useState<Record<string, boolean>>({});
  const [expandedSprites, setExpandedSprites] = useState<Record<string, boolean>>({});
  const [modernZonesCache, setModernZonesCache] = useState<Record<string, SpriteZone[]>>({});
  const [collapsedNodes, setCollapsedNodes] = useState<Record<string, boolean>>({});
  const [ctxMenu, setCtxMenu] = useState<{ x: number; y: number; file: FileEntry } | null>(null);

  // Clear cached Modern sprite zones when switching to another skin/template
  useEffect(() => {
    setModernZonesCache({});
    setExpandedSprites({});
  }, [summary.name, summary.is_classic]);

  useEffect(() => {
    setModernZonesCache({});
    setExpandedSprites({});
  }, [summary.name, summary.is_classic]);

  const classicSheetZonesMap = useMemo(() => {
    const map = new Map<
      string,
      { id: string; title: string; x: number; y: number; w: number; h: number; summary: string }[]
    >();
    for (const s of client.getDocs().skin.classic_sheets) {
      map.set(
        s.file.toLowerCase(),
        s.zones.map((z) => ({
          id: z.id,
          title: z.title,
          x: z.x,
          y: z.y,
          w: z.w,
          h: z.h,
          summary: z.summary,
        }))
      );
    }
    return map;
  }, [client]);

  const getZonesForFile = (file: FileEntry) => {
    if (file.kind !== "image") return [];
    if (summary.is_classic) {
      const base = file.path.split("/").pop()?.toLowerCase() || "";
      return classicSheetZonesMap.get(base) ?? [];
    }
    return (modernZonesCache[file.path] ?? []).map((z) => ({
      id: z.id,
      title: z.label,
      x: z.x,
      y: z.y,
      w: z.w,
      h: z.h,
      summary: z.summary,
    }));
  };

  const toggleExpandSprite = (file: FileEntry) => {
    const nextOpen = !expandedSprites[file.path];
    setExpandedSprites((prev) => ({ ...prev, [file.path]: nextOpen }));
    if (nextOpen && !summary.is_classic && !modernZonesCache[file.path]) {
      try {
        const info = client.decodeImageInfo(file.path);
        setModernZonesCache((prev) => ({ ...prev, [file.path]: info.zones }));
      } catch {
        setModernZonesCache((prev) => ({ ...prev, [file.path]: [] }));
      }
    }
  };

  const searchHits = useMemo(() => {
    if (searchMode !== "content" || filter.trim().length < 2) return [];
    return onSearchText(filter.trim()).slice(0, 80);
  }, [filter, searchMode, onSearchText, summary.files]);

  const groupedFiles = useMemo(() => {
    const q = searchMode === "name" ? filter.trim().toLowerCase() : "";
    const list = summary.files.filter((f) => {
      if (f.is_hi_dpi) return false; // Paired with its 1x base entry via @2x badge
      if (!q) return true;
      if (f.path.toLowerCase().includes(q)) return true;
      if (f.kind === "image" && summary.is_classic) {
        const base = f.path.split("/").pop()?.toLowerCase() || "";
        const zs = classicSheetZonesMap.get(base);
        if (zs && zs.some((z) => z.id.toLowerCase().includes(q) || z.title.toLowerCase().includes(q))) {
          return true;
        }
      }
      return false;
    });

    const code = list.filter(
      (f) => f.kind === "xml" || f.kind === "maki" || f.kind === "config" || f.kind === "text"
    );
    const images = list.filter((f) => f.kind === "image");
    const cursors = list.filter((f) => f.kind === "cursor");
    const other = list.filter((f) => f.kind === "binary");

    return [
      { key: "code", label: "Code & Config", items: code },
      { key: "sprites", label: "Sprites & Bitmaps", items: images },
      { key: "cursors", label: "Cursors (.cur / .ani)", items: cursors },
      { key: "other", label: "Fonts & Binary", items: other },
    ].filter((g) => g.items.length > 0);
  }, [summary.files, filter, searchMode]);

  const toggleGroup = (k: string) =>
    setCollapsedGroups((prev) => ({ ...prev, [k]: !prev[k] }));

  const handleCreateSubmit = (e: React.FormEvent) => {
    e.preventDefault();
    const trimmed = newFileInput.trim();
    if (!trimmed) return;
    onCreateFile(trimmed);
    setNewFileInput("");
    setAddingFile(false);
  };

  const commitRename = () => {
    if (renamingPath && renameDraft.trim() && renameDraft.trim() !== renamingPath) {
      onRenameFile(renamingPath, renameDraft.trim());
    }
    setRenamingPath(null);
  };

  const renderTreeNode = (windowId: number, node: TreeNode, depth: number) => {
    const key = `${windowId}:${node.obj_id}`;
    const hasChildren = node.children.length > 0;
    const isCollapsed = !!collapsedNodes[key];
    const isSelected =
      selectedObj?.windowId === windowId && selectedObj.objId === node.obj_id;
    const isHovered =
      hoveredObj?.windowId === windowId && hoveredObj.objId === node.obj_id;
    const label = node.id || node.tag || node.class_name || `#${node.obj_id}`;

    return (
      <div key={key}>
        <div
          onClick={() => onSelectLayer(windowId, node.obj_id)}
          onMouseEnter={() => onHoverLayer({ windowId, objId: node.obj_id })}
          onMouseLeave={() => onHoverLayer(null)}
          style={{ paddingLeft: `${8 + depth * 13}px` }}
          className={`group flex items-center gap-1 pr-2 py-[3px] text-[12px] cursor-pointer rounded-sm transition-colors ${
            isSelected
              ? "bg-[#1a3a35] text-[#6bf0c6]"
              : isHovered
                ? "bg-[#1b2434] text-slate-100"
                : "text-slate-300 hover:bg-[#171d29]"
          }`}
        >
          {hasChildren ? (
            <button
              type="button"
              onClick={(e) => {
                e.stopPropagation();
                setCollapsedNodes((prev) => ({ ...prev, [key]: !prev[key] }));
              }}
              className="p-0.5 text-slate-500 hover:text-slate-200"
            >
              {isCollapsed ? (
                <ChevronRight className="w-3 h-3" />
              ) : (
                <ChevronDown className="w-3 h-3" />
              )}
            </button>
          ) : (
            <span className="w-4 inline-block shrink-0" />
          )}

          <span
            className={`text-[10px] font-mono-code px-1 rounded shrink-0 ${
              node.is_classic_part
                ? "bg-amber-500/15 text-amber-300"
                : "bg-sky-500/10 text-sky-300"
            }`}
          >
            {node.tag}
          </span>
          <span className="truncate flex-1">{label}</span>
          {!node.visible && <EyeOff className="w-3 h-3 text-slate-600 shrink-0" />}
          {node.visible && (
            <span className="text-[10px] font-mono-code text-slate-600 opacity-0 group-hover:opacity-100 shrink-0">
              {node.rect.width}x{node.rect.height}
            </span>
          )}
        </div>
        {hasChildren &&
          !isCollapsed &&
          node.children.map((ch) => renderTreeNode(windowId, ch, depth + 1))}
      </div>
    );
  };

  return (
    <aside
      className="h-full flex flex-col bg-[#11151d] border-r border-[#222938] select-none relative"
      onClick={() => ctxMenu && setCtxMenu(null)}
    >
      {/* Tab Header */}
      <div className="h-9 px-2 border-b border-[#222938] flex items-center justify-between gap-1 shrink-0">
        <div className="flex items-center gap-0.5 bg-[#0b0e14] p-0.5 rounded-md border border-[#1f2634]">
          <button
            type="button"
            onClick={() => setTab("files")}
            className={`px-2 py-0.5 rounded text-[11.5px] font-medium transition-colors ${
              tab === "files"
                ? "bg-[#1a2433] text-[#5ce0b8]"
                : "text-slate-400 hover:text-slate-200"
            }`}
          >
            Files ({summary.file_count})
          </button>
          <button
            type="button"
            onClick={() => setTab("layers")}
            className={`flex items-center gap-1 px-2 py-0.5 rounded text-[11.5px] font-medium transition-colors ${
              tab === "layers"
                ? "bg-[#1a2433] text-[#5ce0b8]"
                : "text-slate-400 hover:text-slate-200"
            }`}
          >
            <FolderTree className="w-3 h-3" />
            <span>Layers</span>
          </button>
        </div>

        {tab === "files" && (
          <div className="flex items-center gap-0.5">
            <button
              type="button"
              disabled={!summary.can_undo_project}
              onClick={onUndoProject}
              title={
                summary.undo_project_label
                  ? `Undo: ${summary.undo_project_label} (${MOD_KEY}+Z)`
                  : `Undo file change (${MOD_KEY}+Z)`
              }
              className="p-1 rounded hover:bg-[#1c2332] text-slate-400 hover:text-slate-100 disabled:opacity-25 disabled:pointer-events-none transition-colors"
            >
              <Undo2 className="w-3.5 h-3.5" />
            </button>
            <button
              type="button"
              disabled={!summary.can_redo_project}
              onClick={onRedoProject}
              title={
                summary.redo_project_label
                  ? `Redo: ${summary.redo_project_label} (${MOD_KEY}+Shift+Z)`
                  : `Redo file change (${MOD_KEY}+Shift+Z)`
              }
              className="p-1 rounded hover:bg-[#1c2332] text-slate-400 hover:text-slate-100 disabled:opacity-25 disabled:pointer-events-none transition-colors"
            >
              <Redo2 className="w-3.5 h-3.5" />
            </button>
            <button
              type="button"
              onClick={() => setAddingFile((v) => !v)}
              title="Create new file (XML, MAKI .m, README.txt, viscolor.txt, PNG...)"
              className="p-1 rounded hover:bg-[#1c2332] text-slate-400 hover:text-[#4ae3b5] transition-colors"
            >
              <Plus className="w-3.5 h-3.5" />
            </button>
            <label
              title="Upload assets (.png, .bmp, .cur, .ani, .xml, .m, .ttf...)"
              className="p-1 rounded hover:bg-[#1c2332] text-slate-400 hover:text-sky-400 transition-colors cursor-pointer"
            >
              <Upload className="w-3.5 h-3.5" />
              <input
                type="file"
                multiple
                className="hidden"
                onChange={(e) => {
                  if (e.target.files && e.target.files.length > 0) {
                    onUploadFiles(e.target.files);
                    e.target.value = "";
                  }
                }}
              />
            </label>
          </div>
        )}
      </div>

      {tab === "files" ? (
        <>
          {/* New file bar */}
          {addingFile && (
            <form
              onSubmit={handleCreateSubmit}
              className="p-2 border-b border-[#222938] bg-[#0d1118] flex items-center gap-1"
            >
              <input
                autoFocus
                value={newFileInput}
                onChange={(e) => setNewFileInput(e.target.value)}
                placeholder="scripts/foo.m, README.txt..."
                className="flex-1 min-w-0 bg-[#141923] border border-[#324056] focus:border-[#4ae3b5] rounded px-2 py-1 text-[11.5px] text-slate-100 outline-none font-mono-code"
              />
              <button
                type="submit"
                className="px-2 py-1 rounded bg-[#1d4d42] text-[#e6fff7] text-[11px] font-medium hover:bg-[#235e51]"
              >
                Add
              </button>
              <button
                type="button"
                onClick={() => setAddingFile(false)}
                className="p-1 text-slate-500 hover:text-slate-200"
              >
                <X className="w-3.5 h-3.5" />
              </button>
            </form>
          )}

          {/* Filter / Cross-file Search */}
          <div className="p-2 border-b border-[#1d2331] space-y-1.5 shrink-0">
            <div className="relative flex items-center">
              <Search className="w-3.5 h-3.5 text-slate-500 absolute left-2 pointer-events-none" />
              <input
                value={filter}
                onChange={(e) => setFilter(e.target.value)}
                placeholder={
                  searchMode === "name" ? "Filter files..." : "Search inside XML / MAKI / txt..."
                }
                className="w-full bg-[#0b0e14] border border-[#222a3a] focus:border-[#4ae3b5] rounded-md pl-7 pr-14 py-1 text-[12px] text-slate-200 placeholder:text-slate-600 outline-none"
              />
              <button
                type="button"
                onClick={() => setSearchMode((m) => (m === "name" ? "content" : "name"))}
                title={
                  searchMode === "name"
                    ? "Switch to full-text search across XML, MAKI, and config files"
                    : "Switch back to filename filter"
                }
                className={`absolute right-1.5 text-[10px] font-mono-code px-1.5 py-0.5 rounded border ${
                  searchMode === "content"
                    ? "bg-teal-500/20 text-teal-300 border-teal-500/40"
                    : "bg-[#151a24] text-slate-400 border-[#273042] hover:text-slate-200"
                }`}
              >
                {searchMode === "content" ? "Text" : "Name"}
              </button>
            </div>
          </div>

          {/* File list or Search Results */}
          <div className="flex-1 overflow-y-auto py-1.5 px-1 space-y-2">
            {searchMode === "content" && filter.trim().length >= 2 ? (
              <div className="space-y-1 px-1">
                <div className="text-[10.5px] font-semibold uppercase tracking-wider text-slate-500 px-1">
                  {searchHits.length} matches
                </div>
                {searchHits.map((hit, idx) => (
                  <button
                    key={`${hit.path}:${hit.line}:${idx}`}
                    type="button"
                    onClick={() => onOpenFile(hit.path, hit.line)}
                    className="w-full text-left px-2 py-1.5 rounded-md hover:bg-[#1a2232] transition-colors space-y-0.5"
                  >
                    <div className="flex items-center justify-between text-[11px]">
                      <span className="text-[#5ce0b8] font-mono-code truncate">{hit.path}</span>
                      <span className="text-slate-500 font-mono-code shrink-0">:{hit.line}</span>
                    </div>
                    <div className="text-[11px] font-mono-code text-slate-400 truncate">
                      {hit.snippet}
                    </div>
                  </button>
                ))}
                {searchHits.length === 0 && (
                  <div className="text-[12px] text-slate-500 px-2 py-4 text-center">
                    No text matches found.
                  </div>
                )}
              </div>
            ) : (
              groupedFiles.map((group) => {
                const collapsed = !!collapsedGroups[group.key];
                return (
                  <div key={group.key}>
                    <button
                      type="button"
                      onClick={() => toggleGroup(group.key)}
                      className="w-full flex items-center gap-1 px-1.5 py-1 text-[10.5px] font-semibold uppercase tracking-wider text-slate-500 hover:text-slate-300"
                    >
                      {collapsed ? (
                        <ChevronRight className="w-3 h-3" />
                      ) : (
                        <ChevronDown className="w-3 h-3" />
                      )}
                      <span>{group.label}</span>
                      <span className="ml-auto font-mono-code text-slate-600">
                        {group.items.length}
                      </span>
                    </button>

                    {!collapsed && (
                      <div className="space-y-0.5 mt-0.5">
                        {group.items.map((f) => {
                          const isActive =
                            activeFile.toLowerCase() === f.path.toLowerCase() ||
                            (f.hi_dpi_path &&
                              activeFile.toLowerCase() === f.hi_dpi_path.toLowerCase());
                          const isRenaming = renamingPath === f.path;
                          const allZones = f.kind === "image" ? getZonesForFile(f) : [];
                          const canExpand = f.kind === "image" && f.zone_count > 1;
                          const qName = searchMode === "name" ? filter.trim().toLowerCase() : "";
                          const matchingZones =
                            qName && !f.path.toLowerCase().includes(qName)
                              ? allZones.filter(
                                  (z) =>
                                    z.id.toLowerCase().includes(qName) ||
                                    z.title.toLowerCase().includes(qName)
                                )
                              : allZones;
                          const isExpanded =
                            canExpand &&
                            (!!expandedSprites[f.path] ||
                              (qName.length > 0 &&
                                !f.path.toLowerCase().includes(qName) &&
                                matchingZones.length > 0));

                          return (
                            <div key={f.path}>
                              <div
                                onClick={() => !isRenaming && onOpenFile(f.path)}
                                onContextMenu={(e) => {
                                  e.preventDefault();
                                  setCtxMenu({ x: e.clientX, y: e.clientY, file: f });
                                }}
                                className={`group flex items-center gap-1 px-1.5 py-1 rounded-md cursor-pointer transition-colors ${
                                  isActive
                                    ? "bg-[#183833] text-[#6bf0c6] ring-1 ring-[#4ae3b5]/30"
                                    : f.overridden_by
                                      ? "text-slate-500 opacity-60 hover:opacity-85 hover:bg-[#171d29]"
                                      : "text-slate-300 hover:bg-[#171d29] hover:text-slate-100"
                                }`}
                              >
                                {canExpand ? (
                                  <button
                                    type="button"
                                    onClick={(e) => {
                                      e.stopPropagation();
                                      toggleExpandSprite(f);
                                    }}
                                    title={
                                      isExpanded
                                        ? "Collapse sprite zones"
                                        : `Expand ${f.zone_count} sprite zones`
                                    }
                                    className="p-0.5 text-slate-500 hover:text-[#4ae3b5] shrink-0"
                                  >
                                    {isExpanded ? (
                                      <ChevronDown className="w-3 h-3" />
                                    ) : (
                                      <ChevronRight className="w-3 h-3" />
                                    )}
                                  </button>
                                ) : (
                                  <span className="w-4 shrink-0" />
                                )}

                                {fileIcon(f.kind)}
                                {isRenaming ? (
                                  <input
                                    autoFocus
                                    value={renameDraft}
                                    onClick={(e) => e.stopPropagation()}
                                    onChange={(e) => setRenameDraft(e.target.value)}
                                    onBlur={commitRename}
                                    onKeyDown={(e) => {
                                      if (e.key === "Enter") commitRename();
                                      if (e.key === "Escape") setRenamingPath(null);
                                    }}
                                    className="flex-1 min-w-0 bg-[#0b0e14] border border-[#4ae3b5] rounded px-1 py-0 text-[12px] text-white outline-none font-mono-code"
                                  />
                                ) : (
                                  <span
                                    className={`truncate flex-1 text-[12px] font-mono-code ${
                                      f.overridden_by ? "line-through decoration-slate-600" : ""
                                    }`}
                                    title={
                                      f.overridden_by
                                        ? `${f.path} (${formatBytes(f.size)}) - overridden by edited ${f.overridden_by}`
                                        : `${f.path} (${formatBytes(f.size)})`
                                    }
                                  >
                                    {f.path}
                                  </span>
                                )}

                                {f.path.toLowerCase().endsWith(".maki") &&
                                  (f.overridden_by ? (
                                    <span
                                      className="text-[9px] font-mono-code px-1 rounded bg-slate-800 text-slate-400 border border-slate-700 shrink-0 group-hover:hidden"
                                      title={`Overridden by edited ${f.overridden_by}: both preview and export compile the .m source`}
                                    >
                                      from .m
                                    </span>
                                  ) : (
                                    <span
                                      className="text-[9px] font-mono-code px-1 rounded bg-sky-500/15 text-sky-300 border border-sky-500/30 shrink-0 group-hover:hidden"
                                      title="Compiled MAKI bytecode (opens decompiled .m / bytecode view)"
                                    >
                                      bin
                                    </span>
                                  ))}

                                {f.compat && (
                                  <span
                                    className="text-[9px] font-mono-code px-1 rounded bg-amber-500/15 text-amber-300 border border-amber-500/30 shrink-0 group-hover:hidden"
                                    title={f.compat.note}
                                  >
                                    {f.compat.badge}
                                  </span>
                                )}

                                {f.has_hi_dpi && (
                                  <span
                                    className="text-[9.5px] font-mono-code font-semibold px-1 rounded bg-teal-500/20 text-teal-300 border border-teal-500/30 shrink-0"
                                    title={`Walkit-only @2x HiDPI companion: ${f.hi_dpi_path} (Winamp 5 ignores @2x and uses 1x)`}
                                  >
                                    2x
                                  </span>
                                )}

                                {!isRenaming && (
                                  <div className="hidden group-hover:flex items-center gap-0.5 shrink-0">
                                    <button
                                      type="button"
                                      title="Rename file"
                                      onClick={(e) => {
                                        e.stopPropagation();
                                        setRenamingPath(f.path);
                                        setRenameDraft(f.path);
                                      }}
                                      className="p-0.5 rounded hover:bg-[#263044] text-slate-400 hover:text-white"
                                    >
                                      <Pencil className="w-3 h-3" />
                                    </button>
                                    <button
                                      type="button"
                                      title="Delete file"
                                      onClick={(e) => {
                                        e.stopPropagation();
                                        onDeleteFile(f.path, f.has_hi_dpi);
                                      }}
                                      className="p-0.5 rounded hover:bg-rose-500/20 text-slate-400 hover:text-rose-300"
                                    >
                                      <Trash2 className="w-3 h-3" />
                                    </button>
                                  </div>
                                )}
                              </div>

                              {/* Expanded Sprite Zones Child List */}
                              {isExpanded && (
                                <div className="ml-5 pl-2 border-l border-[#222a3a] my-0.5 space-y-0.5">
                                  {matchingZones.length === 0 ? (
                                    <div className="text-[11px] text-slate-500 px-2 py-1 italic">
                                      No mapped bitmap zones
                                    </div>
                                  ) : (
                                    matchingZones.map((z) => {
                                      const isZoneSel =
                                        isActive &&
                                        !!activeZoneId &&
                                        activeZoneId.toLowerCase() === z.id.toLowerCase();
                                      return (
                                        <div
                                          key={z.id}
                                          onClick={() => onSelectSpriteZone(f.path, z.id, false)}
                                          title={`${z.title} (${z.x}, ${z.y} · ${z.w}×${z.h}) - ${z.summary}`}
                                          className={`group/z flex items-center gap-1.5 px-1.5 py-[3px] rounded cursor-pointer text-[11px] transition-colors ${
                                            isZoneSel
                                              ? "bg-amber-500/20 text-amber-200 ring-1 ring-amber-400/40"
                                              : "text-slate-400 hover:bg-[#181f2c] hover:text-slate-100"
                                          }`}
                                        >
                                          <span className="w-1.5 h-1.5 rounded-sm bg-amber-400/75 shrink-0" />
                                          <span className="font-mono-code truncate flex-1">
                                            {z.id}
                                          </span>
                                          <span className="text-[9.5px] font-mono-code text-slate-600 group-hover/z:hidden shrink-0">
                                            {z.w}×{z.h}
                                          </span>
                                          <button
                                            type="button"
                                            onClick={(e) => {
                                              e.stopPropagation();
                                              onSelectSpriteZone(f.path, z.id, true);
                                            }}
                                            title={`Open & lock painting strictly inside ${z.id}`}
                                            className="hidden group-hover/z:inline-flex p-0.5 rounded hover:bg-amber-500/25 text-amber-300 shrink-0"
                                          >
                                            <Lock className="w-2.5 h-2.5" />
                                          </button>
                                        </div>
                                      );
                                    })
                                  )}
                                </div>
                              )}
                            </div>
                          );
                        })}
                      </div>
                    )}
                  </div>
                );
              })
            )}
          </div>
        </>
      ) : (
        /* Layers / Window Hierarchy Tab */
        <div className="flex-1 overflow-y-auto py-2 px-1 space-y-2">
          {windows.length === 0 ? (
            <div className="text-[12px] text-slate-500 p-4 text-center">
              No visible windows to inspect.
            </div>
          ) : (
            windows.map((win) => {
              const tree = windowTrees[win.id];
              return (
                <div key={win.id} className="space-y-0.5">
                  <div className="flex items-center gap-1.5 px-2 py-1 text-[11px] font-semibold text-slate-300 bg-[#151a24] rounded-md border border-[#222a3a]">
                    <Eye className="w-3 h-3 text-[#4ae3b5]" />
                    <span className="truncate">{win.container}</span>
                    <span className="text-slate-500 font-mono-code text-[10px] ml-auto">
                      {win.layout} ({win.width}x{win.height})
                    </span>
                  </div>
                  {tree ? (
                    <div className="mt-1">{renderTreeNode(win.id, tree, 0)}</div>
                  ) : (
                    <div className="text-[11px] text-slate-500 px-3 py-1">Loading tree...</div>
                  )}
                </div>
              );
            })
          )}
        </div>
      )}

      {/* Right-click Context Menu for Files */}
      {ctxMenu && (
        <div
          style={{ left: ctxMenu.x, top: ctxMenu.y }}
          className="fixed z-50 w-48 bg-[#151b26] border border-[#2e394f] rounded-lg shadow-2xl py-1 text-[12px]"
          onClick={(e) => e.stopPropagation()}
        >
          <button
            type="button"
            onClick={() => {
              onOpenFile(ctxMenu.file.path);
              setCtxMenu(null);
            }}
            className="w-full text-left px-3 py-1.5 text-slate-200 hover:bg-[#20293b] flex items-center gap-2"
          >
            <Sparkles className="w-3.5 h-3.5 text-[#4ae3b5]" />
            <span>Open</span>
          </button>
          <button
            type="button"
            onClick={() => {
              setRenamingPath(ctxMenu.file.path);
              setRenameDraft(ctxMenu.file.path);
              setCtxMenu(null);
            }}
            className="w-full text-left px-3 py-1.5 text-slate-200 hover:bg-[#20293b] flex items-center gap-2"
          >
            <Pencil className="w-3.5 h-3.5 text-sky-400" />
            <span>Rename</span>
          </button>
          <div className="my-1 border-t border-[#242e40]" />
          <button
            type="button"
            onClick={() => {
              onDeleteFile(ctxMenu.file.path, ctxMenu.file.has_hi_dpi);
              setCtxMenu(null);
            }}
            className="w-full text-left px-3 py-1.5 text-rose-300 hover:bg-rose-500/15 flex items-center gap-2"
          >
            <Trash2 className="w-3.5 h-3.5" />
            <span>Delete{ctxMenu.file.has_hi_dpi ? " (1x + 2x)" : ""}</span>
          </button>
        </div>
      )}
    </aside>
  );
};
