// SPDX-License-Identifier: GPL-3.0-or-later

import React, { useEffect, useMemo, useRef, useState } from "react";
import { AlertTriangle, BookOpen, ExternalLink, Search, X } from "lucide-react";
import type { CombinedDocsDb } from "../types/studio";

interface DocsModalProps {
  open: boolean;
  onClose: () => void;
  docs: CombinedDocsDb;
  initialTab?: "xml" | "maki" | "classic" | "cursors";
  initialQuery?: string;
  initialZoneId?: string;
}

export const DocsModal: React.FC<DocsModalProps> = ({
  open,
  onClose,
  docs,
  initialTab = "xml",
  initialQuery = "",
  initialZoneId = "",
}) => {
  const [tab, setTab] = useState<"xml" | "maki" | "classic" | "cursors">(initialTab);
  const [query, setQuery] = useState(initialQuery);
  const [selectedKey, setSelectedKey] = useState<string>("");
  const [highlightZoneId, setHighlightZoneId] = useState<string>(initialZoneId);
  const highlightedZoneRef = useRef<HTMLDivElement | null>(null);

  useEffect(() => {
    if (open) {
      setTab(initialTab);
      // Select the requested target cleanly without trapping the user in a search filter
      setQuery("");
      setSelectedKey(initialQuery);
      setHighlightZoneId(initialZoneId);
    }
  }, [open, initialTab, initialQuery, initialZoneId]);

  useEffect(() => {
    if (!open || tab !== "classic" || !highlightZoneId) return;
    const id = window.setTimeout(() => {
      highlightedZoneRef.current?.scrollIntoView({
        block: "center",
        behavior: "smooth",
      });
    }, 30);
    return () => window.clearTimeout(id);
  }, [open, tab, selectedKey, highlightZoneId]);

  const q = query.trim().toLowerCase();

  const xmlItems = useMemo(
    () =>
      docs.skin.modern_elements.filter(
        (e) =>
          !q ||
          e.tag.toLowerCase().includes(q) ||
          e.title.toLowerCase().includes(q) ||
          e.summary.toLowerCase().includes(q)
      ),
    [docs, q]
  );

  const makiLanguageItems = useMemo(
    () =>
      (docs.maki.language ?? []).filter(
        (l) =>
          !q ||
          l.id.toLowerCase().includes(q) ||
          l.title.toLowerCase().includes(q) ||
          l.summary.toLowerCase().includes(q) ||
          l.syntax.toLowerCase().includes(q) ||
          l.items.some(
            (it) => it.name.toLowerCase().includes(q) || it.desc.toLowerCase().includes(q)
          )
      ),
    [docs, q]
  );

  const makiItems = useMemo(
    () =>
      docs.maki.classes.filter(
        (c) =>
          !q ||
          c.name.toLowerCase().includes(q) ||
          c.summary.toLowerCase().includes(q) ||
          c.methods.some((m) => m.name.toLowerCase().includes(q)) ||
          c.events.some((ev) => ev.name.toLowerCase().includes(q))
      ),
    [docs, q]
  );

  const sheetItems = useMemo(
    () =>
      docs.skin.classic_sheets.filter(
        (s) =>
          !q ||
          s.file.toLowerCase().includes(q) ||
          s.title.toLowerCase().includes(q) ||
          s.zones.some(
            (z) => z.id.toLowerCase().includes(q) || z.title.toLowerCase().includes(q)
          )
      ),
    [docs, q]
  );

  const cursorItems = useMemo(
    () =>
      docs.skin.classic_cursors.filter(
        (c) =>
          !q ||
          c.file.toLowerCase().includes(q) ||
          c.window.toLowerCase().includes(q) ||
          c.summary.toLowerCase().includes(q)
      ),
    [docs, q]
  );

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, onClose]);

  if (!open) return null;

  const selectedXml =
    xmlItems.find((e) => e.tag.toLowerCase() === selectedKey.toLowerCase()) || xmlItems[0];
  const selectedMakiLang =
    makiLanguageItems.find((l) => l.id.toLowerCase() === selectedKey.toLowerCase()) ||
    (!makiItems.some((c) => c.name.toLowerCase() === selectedKey.toLowerCase()) &&
    makiItems.length === 0
      ? makiLanguageItems[0]
      : undefined);
  const selectedMaki = selectedMakiLang
    ? undefined
    : makiItems.find((c) => c.name.toLowerCase() === selectedKey.toLowerCase()) || makiItems[0];
  const selectedSheet =
    sheetItems.find((s) => s.file.toLowerCase() === selectedKey.toLowerCase()) || sheetItems[0];

  return (
    <div
      className="fixed inset-0 z-50 bg-black/65 backdrop-blur-[2px] flex items-center justify-center p-4"
      onClick={onClose}
    >
      <div
        className="w-full max-w-5xl h-[82vh] bg-[#131822] border border-[#2d374c] rounded-2xl shadow-2xl flex flex-col overflow-hidden"
        onClick={(e) => e.stopPropagation()}
      >
        {/* Header */}
        <div className="px-4 py-2.5 border-b border-[#222a3a] flex flex-wrap items-center gap-3 shrink-0">
          <div className="flex items-center gap-2">
            <BookOpen className="w-4 h-4 text-[#4ae3b5]" />
            <h2 className="text-[14px] font-semibold text-slate-100">
              Walkit Schema &amp; Skinning Reference
            </h2>
          </div>

          <div className="flex items-center bg-[#0b0e14] border border-[#222a3a] rounded-lg p-0.5 gap-0.5 text-[12px]">
            {(
              [
                {
                  id: "xml",
                  label: q
                    ? `XML (${xmlItems.length}/${docs.skin.modern_elements.length})`
                    : `XML (${docs.skin.modern_elements.length})`,
                },
                {
                  id: "maki",
                  label: q
                    ? `MAKI (${makiItems.length}/${docs.maki.classes.length})`
                    : `MAKI (${docs.maki.classes.length})`,
                },
                {
                  id: "classic",
                  label: q
                    ? `Classic Sheets (${sheetItems.length}/${docs.skin.classic_sheets.length})`
                    : `Classic Sheets (${docs.skin.classic_sheets.length})`,
                },
                {
                  id: "cursors",
                  label: q
                    ? `Cursors (${cursorItems.length}/${docs.skin.classic_cursors.length})`
                    : `Cursors (${docs.skin.classic_cursors.length})`,
                },
              ] as const
            ).map((t) => (
              <button
                key={t.id}
                type="button"
                onClick={() => {
                  setTab(t.id);
                  setSelectedKey("");
                }}
                className={`px-2.5 py-1 rounded-md font-medium ${
                  tab === t.id
                    ? "bg-[#1a3330] text-[#5ce0b8]"
                    : "text-slate-400 hover:text-slate-200"
                }`}
              >
                {t.label}
              </button>
            ))}
          </div>

          <div className="relative flex-1 min-w-[180px] max-w-xs">
            <Search className="w-3.5 h-3.5 text-slate-500 absolute left-2.5 top-1/2 -translate-y-1/2" />
            <input
              value={query}
              onChange={(e) => setQuery(e.target.value)}
              placeholder="Search tags, methods, zones..."
              className="w-full bg-[#0b0e14] border border-[#263044] focus:border-[#4ae3b5] rounded-md pl-8 pr-7 py-1 text-[12px] text-slate-200 outline-none"
            />
            {query && (
              <button
                type="button"
                onClick={() => setQuery("")}
                aria-label="Clear search"
                className="absolute right-2 top-1/2 -translate-y-1/2 text-slate-500 hover:text-slate-200"
              >
                <X className="w-3.5 h-3.5" />
              </button>
            )}
          </div>

          <a
            href="https://mattijsf.github.io/walkit/skinning/"
            target="_blank"
            rel="noopener noreferrer"
            className="flex items-center gap-1 text-[12px] text-[#5ce0b8] hover:underline ml-auto"
          >
            <span>Full Guide</span>
            <ExternalLink className="w-3.5 h-3.5" />
          </a>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close reference modal"
            title="Close (Esc)"
            className="p-1 rounded hover:bg-[#1e2636] text-slate-400 hover:text-white"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        {/* Body */}
        {tab === "cursors" ? (
          <div className="flex-1 overflow-y-auto p-4">
            <div className="grid grid-cols-1 md:grid-cols-2 gap-2.5">
              {cursorItems.map((c) => (
                <div
                  key={c.file}
                  className="bg-[#0e121a] border border-[#222a3a] rounded-xl p-3 space-y-1"
                >
                  <div className="flex items-center justify-between">
                    <span className="font-mono-code font-semibold text-[#5ce0b8] text-[12.5px]">
                      {c.file}
                    </span>
                    <span className="text-[10.5px] px-1.5 py-0.5 rounded bg-violet-500/15 text-violet-300">
                      {c.window}
                    </span>
                  </div>
                  <p className="text-[12px] text-slate-300">{c.summary}</p>
                </div>
              ))}
            </div>
          </div>
        ) : (
          <div className="flex-1 flex min-h-0">
            {/* Sidebar List */}
            <div className="w-60 shrink-0 border-r border-[#222a3a] overflow-y-auto p-2 space-y-0.5 bg-[#0f131b]">
              {tab === "xml" &&
                xmlItems.map((e) => (
                  <button
                    key={e.tag}
                    type="button"
                    onClick={() => setSelectedKey(e.tag)}
                    className={`w-full text-left px-2.5 py-1.5 rounded-md text-[12px] font-mono-code flex items-center justify-between ${
                      selectedXml?.tag === e.tag
                        ? "bg-[#1a3a35] text-[#6bf0c6]"
                        : "text-slate-300 hover:bg-[#171d29]"
                    }`}
                  >
                    <span className="truncate">&lt;{e.tag}&gt;</span>
                    <span className="text-[10px] text-slate-500">{e.category}</span>
                  </button>
                ))}

              {tab === "maki" && (
                <>
                  {makiLanguageItems.length > 0 && (
                    <div className="mb-2">
                      <div className="px-2 py-1 text-[10px] font-semibold uppercase tracking-wider text-slate-500">
                        Language &amp; Headers
                      </div>
                      {makiLanguageItems.map((l) => (
                        <button
                          key={l.id}
                          type="button"
                          onClick={() => setSelectedKey(l.id)}
                          className={`w-full text-left px-2.5 py-1.5 rounded-md text-[12px] font-mono-code flex items-center justify-between ${
                            selectedMakiLang?.id === l.id
                              ? "bg-[#1a3a35] text-[#6bf0c6]"
                              : "text-slate-300 hover:bg-[#171d29]"
                          }`}
                        >
                          <span className="truncate">{l.id}</span>
                          <span className="text-[10px] text-amber-300/80 font-sans">
                            {l.kind}
                          </span>
                        </button>
                      ))}
                    </div>
                  )}
                  {makiItems.length > 0 && (
                    <div>
                      <div className="px-2 py-1 text-[10px] font-semibold uppercase tracking-wider text-slate-500">
                        Classes ({makiItems.length})
                      </div>
                      {makiItems.map((c) => (
                        <button
                          key={c.name}
                          type="button"
                          onClick={() => setSelectedKey(c.name)}
                          className={`w-full text-left px-2.5 py-1.5 rounded-md text-[12px] font-mono-code flex items-center justify-between ${
                            selectedMaki?.name === c.name
                              ? "bg-[#1a3a35] text-[#6bf0c6]"
                              : "text-slate-300 hover:bg-[#171d29]"
                          }`}
                        >
                          <span className="truncate">{c.name}</span>
                          <span className="text-[10px] text-slate-500">
                            {c.methods.length + c.events.length}
                          </span>
                        </button>
                      ))}
                    </div>
                  )}
                </>
              )}

              {tab === "classic" &&
                sheetItems.map((s) => (
                  <button
                    key={s.file}
                    type="button"
                    onClick={() => setSelectedKey(s.file)}
                    className={`w-full text-left px-2.5 py-1.5 rounded-md text-[12px] font-mono-code flex items-center justify-between ${
                      selectedSheet?.file === s.file
                        ? "bg-[#1a3a35] text-[#6bf0c6]"
                        : "text-slate-300 hover:bg-[#171d29]"
                    }`}
                  >
                    <span className="truncate">{s.file}</span>
                    <span className="text-[10px] text-slate-500">{s.zones.length}z</span>
                  </button>
                ))}
            </div>

            {/* Detail Pane */}
            <div className="flex-1 overflow-y-auto p-5 space-y-4">
              {tab === "xml" && selectedXml && (
                <>
                  <div className="flex items-center gap-2.5 flex-wrap">
                    <h3 className="text-[17px] font-mono-code font-bold text-[#5ce0b8]">
                      &lt;{selectedXml.tag}&gt;
                    </h3>
                    <span className="text-[13px] text-slate-300">{selectedXml.title}</span>
                    {selectedXml.maki_class && (
                      <span className="text-[11px] font-mono-code px-2 py-0.5 rounded bg-sky-500/15 text-sky-300">
                        MAKI: {selectedXml.maki_class}
                      </span>
                    )}
                    {selectedXml.compat && (
                      <span className="text-[11px] font-mono-code px-2 py-0.5 rounded bg-amber-500/15 text-amber-300 border border-amber-500/30">
                        {selectedXml.compat.badge}
                      </span>
                    )}
                  </div>
                  {selectedXml.compat && (
                    <div className="p-2.5 rounded-lg bg-amber-500/10 border border-amber-500/30 flex items-start gap-2 text-[12px] text-amber-100">
                      <AlertTriangle className="w-4 h-4 text-amber-400 shrink-0 mt-0.5" />
                      <span>{selectedXml.compat.note}</span>
                    </div>
                  )}
                  <p className="text-[13px] text-slate-300 leading-relaxed">
                    {selectedXml.summary}
                  </p>
                  {selectedXml.example && (
                    <pre className="bg-[#0b0e14] border border-[#222a3a] rounded-lg p-3 text-[12px] font-mono-code text-amber-200 overflow-x-auto">
                      {selectedXml.example}
                    </pre>
                  )}
                  {selectedXml.attrs.length > 0 && (
                    <div className="space-y-1.5">
                      <div className="text-[11px] uppercase tracking-wider font-semibold text-slate-500">
                        Attributes ({selectedXml.attrs.length})
                      </div>
                      <div className="divide-y divide-[#1e2534] border border-[#222a3a] rounded-lg overflow-hidden">
                        {selectedXml.attrs.map((a) => (
                          <div
                            key={a.name}
                            className="p-2.5 bg-[#0e121a] flex items-start gap-3 text-[12px]"
                          >
                            <code className="text-sky-300 font-semibold w-32 shrink-0">
                              {a.name}
                            </code>
                            <code className="text-violet-300 text-[11px] w-20 shrink-0">
                              {a.type}
                            </code>
                            <span className="text-slate-300">{a.desc}</span>
                          </div>
                        ))}
                      </div>
                    </div>
                  )}
                </>
              )}

              {tab === "maki" && selectedMakiLang && (
                <>
                  <div className="flex items-center gap-2.5 flex-wrap">
                    <h3 className="text-[17px] font-mono-code font-bold text-[#5ce0b8]">
                      {selectedMakiLang.title}
                    </h3>
                    <span className="text-[11px] font-mono-code px-2 py-0.5 rounded bg-amber-500/15 text-amber-300 border border-amber-500/30">
                      {selectedMakiLang.kind}
                    </span>
                  </div>
                  <p className="text-[13px] text-slate-300 leading-relaxed">
                    {selectedMakiLang.summary}
                  </p>
                  {selectedMakiLang.syntax && (
                    <div className="space-y-1">
                      <div className="text-[11px] uppercase tracking-wider font-semibold text-slate-500">
                        Syntax
                      </div>
                      <pre className="bg-[#0b0e14] border border-[#222a3a] rounded-lg p-3 text-[12px] font-mono-code text-sky-200 overflow-x-auto">
                        {selectedMakiLang.syntax}
                      </pre>
                    </div>
                  )}
                  {selectedMakiLang.example && (
                    <div className="space-y-1">
                      <div className="text-[11px] uppercase tracking-wider font-semibold text-slate-500">
                        Example
                      </div>
                      <pre className="bg-[#0b0e14] border border-[#222a3a] rounded-lg p-3 text-[12px] font-mono-code text-amber-200 overflow-x-auto">
                        {selectedMakiLang.example}
                      </pre>
                    </div>
                  )}
                  {selectedMakiLang.items.length > 0 && (
                    <div className="space-y-1.5">
                      <div className="text-[11px] uppercase tracking-wider font-semibold text-teal-300">
                        Reference ({selectedMakiLang.items.length})
                      </div>
                      <div className="divide-y divide-[#1e2534] border border-[#222a3a] rounded-lg overflow-hidden">
                        {selectedMakiLang.items.map((it, i) => (
                          <div key={i} className="p-2.5 bg-[#0e121a] space-y-0.5">
                            <code className="text-[12px] text-teal-200 font-semibold">
                              {it.name}
                            </code>
                            <div className="text-[11.5px] text-slate-400">{it.desc}</div>
                          </div>
                        ))}
                      </div>
                    </div>
                  )}
                </>
              )}

              {tab === "maki" && selectedMaki && (
                <>
                  <div className="flex items-center gap-2.5 flex-wrap">
                    <h3 className="text-[17px] font-mono-code font-bold text-[#5ce0b8]">
                      {selectedMaki.name}
                    </h3>
                    {selectedMaki.parent && (
                      <span className="text-[11.5px] font-mono-code px-2 py-0.5 rounded bg-sky-500/15 text-sky-300">
                        extends {selectedMaki.parent}
                      </span>
                    )}
                    <span className="text-[11px] font-mono-code text-slate-500 ml-auto">
                      {selectedMaki.guid}
                    </span>
                  </div>
                  {selectedMaki.summary && (
                    <p className="text-[13px] text-slate-300 leading-relaxed">
                      {selectedMaki.summary}
                    </p>
                  )}
                  {selectedMaki.events.length > 0 && (
                    <div className="space-y-1.5">
                      <div className="text-[11px] uppercase tracking-wider font-semibold text-amber-300">
                        Events ({selectedMaki.events.length})
                      </div>
                      <div className="divide-y divide-[#1e2534] border border-[#222a3a] rounded-lg overflow-hidden">
                        {selectedMaki.events.map((ev, i) => (
                          <div key={i} className="p-2.5 bg-[#0e121a] space-y-0.5">
                            <div className="font-mono-code text-[12px] text-amber-200">
                              {ev.sig}
                            </div>
                            {ev.desc && <div className="text-[11.5px] text-slate-400">{ev.desc}</div>}
                          </div>
                        ))}
                      </div>
                    </div>
                  )}
                  {selectedMaki.methods.length > 0 && (
                    <div className="space-y-1.5">
                      <div className="text-[11px] uppercase tracking-wider font-semibold text-sky-300">
                        Methods ({selectedMaki.methods.length})
                      </div>
                      <div className="divide-y divide-[#1e2534] border border-[#222a3a] rounded-lg overflow-hidden">
                        {selectedMaki.methods.map((m, i) => (
                          <div key={i} className="p-2.5 bg-[#0e121a] space-y-0.5">
                            <div className="flex items-center justify-between gap-2">
                              <code className="text-[12px] text-teal-200">{m.sig}</code>
                              <code className="text-[11px] text-violet-300">→ {m.ret}</code>
                            </div>
                            {m.desc && <div className="text-[11.5px] text-slate-400">{m.desc}</div>}
                          </div>
                        ))}
                      </div>
                    </div>
                  )}
                </>
              )}

              {tab === "classic" && selectedSheet && (
                <>
                  <div className="flex items-center gap-2.5 flex-wrap">
                    <h3 className="text-[17px] font-mono-code font-bold text-[#5ce0b8]">
                      {selectedSheet.file}
                    </h3>
                    <span className="text-[13px] text-slate-300">{selectedSheet.title}</span>
                    <span className="text-[11px] font-mono-code px-2 py-0.5 rounded bg-amber-500/15 text-amber-300">
                      {selectedSheet.dimensions}
                    </span>
                    {selectedSheet.compat && (
                      <span className="text-[11px] font-mono-code px-2 py-0.5 rounded bg-amber-500/20 text-amber-200 border border-amber-500/40">
                        {selectedSheet.compat.badge}
                      </span>
                    )}
                  </div>
                  {selectedSheet.compat && (
                    <div className="p-2.5 rounded-lg bg-amber-500/10 border border-amber-500/30 flex items-start gap-2 text-[12px] text-amber-100">
                      <AlertTriangle className="w-4 h-4 text-amber-400 shrink-0 mt-0.5" />
                      <span>{selectedSheet.compat.note}</span>
                    </div>
                  )}
                  <p className="text-[13px] text-slate-300 leading-relaxed">
                    {selectedSheet.summary}
                  </p>
                  {selectedSheet.zones.length > 0 && (
                    <div className="space-y-1.5">
                      <div className="text-[11px] uppercase tracking-wider font-semibold text-slate-500">
                        Sprite Zones ({selectedSheet.zones.length})
                      </div>
                      <div className="divide-y divide-[#1e2534] border border-[#222a3a] rounded-lg overflow-hidden">
                        {selectedSheet.zones.map((z) => {
                          const isHl =
                            !!highlightZoneId &&
                            z.id.toLowerCase() === highlightZoneId.toLowerCase();
                          return (
                            <div
                              key={z.id}
                              ref={isHl ? highlightedZoneRef : undefined}
                              onClick={() => setHighlightZoneId(z.id)}
                              className={`p-2.5 space-y-0.5 cursor-pointer transition-colors ${
                                isHl
                                  ? "bg-amber-500/15 ring-1 ring-inset ring-amber-400/60"
                                  : "bg-[#0e121a] hover:bg-[#141a26]"
                              }`}
                            >
                              <div className="flex items-center justify-between gap-2">
                                <div className="flex items-center gap-2">
                                  <code className="text-[12px] text-amber-300 font-semibold">
                                    {z.id}
                                  </code>
                                  {isHl && (
                                    <span className="text-[10px] font-semibold uppercase tracking-wide px-1.5 py-0.5 rounded bg-amber-400 text-[#0c0f15]">
                                      Selected
                                    </span>
                                  )}
                                </div>
                                <code className="text-[11px] text-slate-500">
                                  ({z.x}, {z.y}) · {z.w}×{z.h}
                                </code>
                              </div>
                              <div className="text-[12px] text-slate-200 font-medium">{z.title}</div>
                              <div className="text-[11.5px] text-slate-400">{z.summary}</div>
                            </div>
                          );
                        })}
                      </div>
                    </div>
                  )}
                </>
              )}
            </div>
          </div>
        )}
      </div>
    </div>
  );
};
