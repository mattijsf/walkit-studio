// SPDX-License-Identifier: GPL-3.0-or-later

import React, { useEffect, useState } from "react";
import { Globe, Loader2, X } from "lucide-react";

interface OpenUrlModalProps {
  open: boolean;
  onClose: () => void;
  onLoadUrl: (url: string, friendlyName?: string) => Promise<void>;
}

const PRESET_SKINS = [
  {
    label: "Winamp Classic (Original .wsz)",
    name: "Winamp Classic.wsz",
    url: "https://r2.webampskins.org/skins/5e4f10275dcb1fb211d4a8b4f1bda236.wsz",
  },
  {
    label: "Winamp Modern 5.66 (.wal)",
    name: "Winamp Modern.wal",
    url: "https://raw.githubusercontent.com/captbaritone/webamp/master/packages/webamp-modern/assets/skins/WinampModern566.wal",
  },
];

export const OpenUrlModal: React.FC<OpenUrlModalProps> = ({ open, onClose, onLoadUrl }) => {
  const [url, setUrl] = useState("");
  const [name, setName] = useState("");
  const [loading, setLoading] = useState(false);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    if (!open) return;
    const onKey = (e: KeyboardEvent) => {
      if (e.key === "Escape") onClose();
    };
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  }, [open, onClose]);

  if (!open) return null;

  const handleSubmit = async (targetUrl: string, targetName?: string) => {
    const clean = targetUrl.trim();
    if (!clean) return;
    setLoading(true);
    setError(null);
    try {
      await onLoadUrl(clean, targetName?.trim() || undefined);
      setUrl("");
      setName("");
      onClose();
    } catch (e) {
      setError(String(e));
    } finally {
      setLoading(false);
    }
  };

  return (
    <div
      className="fixed inset-0 z-50 bg-black/65 backdrop-blur-[2px] flex items-center justify-center p-4"
      onClick={onClose}
    >
      <div
        className="w-full max-w-lg bg-[#131822] border border-[#2d374c] rounded-2xl shadow-2xl overflow-hidden"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="px-4 py-3 border-b border-[#222a3a] flex items-center justify-between">
          <div className="flex items-center gap-2">
            <Globe className="w-4 h-4 text-[#4ae3b5]" />
            <h2 className="text-[14px] font-semibold text-slate-100">Open Remote Skin URL</h2>
          </div>
          <button
            type="button"
            onClick={onClose}
            aria-label="Close open URL modal"
            title="Close (Esc)"
            className="p-1 rounded hover:bg-[#1e2636] text-slate-400 hover:text-white"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <form
          onSubmit={(e) => {
            e.preventDefault();
            void handleSubmit(url, name);
          }}
          className="p-4 space-y-3"
        >
          <div className="space-y-1">
            <label className="text-[11.5px] text-slate-400">
              Direct CORS-enabled .wsz or .wal URL
            </label>
            <input
              autoFocus
              type="url"
              required
              value={url}
              onChange={(e) => setUrl(e.target.value)}
              placeholder="https://r2.webampskins.org/skins/..."
              className="w-full bg-[#0b0e14] border border-[#283246] focus:border-[#4ae3b5] rounded-md px-2.5 py-1.5 text-[12.5px] font-mono-code text-slate-100 outline-none"
            />
          </div>

          <div className="space-y-1">
            <label className="text-[11.5px] text-slate-400">
              Display / Export Name (optional)
            </label>
            <input
              type="text"
              value={name}
              onChange={(e) => setName(e.target.value)}
              placeholder="My Skin.wsz"
              className="w-full bg-[#0b0e14] border border-[#283246] focus:border-[#4ae3b5] rounded-md px-2.5 py-1.5 text-[12.5px] text-slate-100 outline-none"
            />
          </div>

          {error && (
            <div className="p-2.5 rounded-lg bg-rose-500/10 border border-rose-500/35 text-[12px] text-rose-200 font-mono-code">
              {error}
            </div>
          )}

          <div className="pt-1 flex items-center justify-end gap-2">
            <button
              type="button"
              onClick={onClose}
              className="px-3 py-1.5 rounded-md text-[12px] text-slate-400 hover:text-slate-200"
            >
              Cancel
            </button>
            <button
              type="submit"
              disabled={loading}
              className="flex items-center gap-1.5 px-3.5 py-1.5 rounded-md bg-[#1a433b] hover:bg-[#22584d] border border-[#368875] text-[#e6fff7] text-[12px] font-medium disabled:opacity-50"
            >
              {loading && <Loader2 className="w-3.5 h-3.5 animate-spin" />}
              <span>Load Skin</span>
            </button>
          </div>

          <div className="pt-3 border-t border-[#202736] space-y-1.5">
            <div className="text-[10.5px] uppercase tracking-wider font-semibold text-slate-500">
              Quick Load Iconic Skins
            </div>
            <div className="flex flex-wrap gap-2">
              {PRESET_SKINS.map((p) => (
                <button
                  key={p.name}
                  type="button"
                  disabled={loading}
                  onClick={() => void handleSubmit(p.url, p.name)}
                  className="px-2.5 py-1 rounded-md bg-[#171e2b] hover:bg-[#202a3d] border border-[#2a364c] text-[11.5px] text-sky-300"
                >
                  {p.label}
                </button>
              ))}
            </div>
          </div>
        </form>
      </div>
    </div>
  );
};
