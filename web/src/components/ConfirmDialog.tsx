// SPDX-License-Identifier: GPL-3.0-or-later

import React, { useEffect } from "react";
import { AlertTriangle, Download, X } from "lucide-react";

export interface ConfirmDialogRequest {
  title: string;
  description: string;
  confirmLabel: string;
  tone?: "danger" | "warn";
  showBackup?: boolean;
  onConfirm: () => void | Promise<void>;
}

interface ConfirmDialogProps {
  request: ConfirmDialogRequest | null;
  exportFilename?: string;
  onExportBackup?: () => void;
  onCancel: () => void;
}

export const ConfirmDialog: React.FC<ConfirmDialogProps> = ({
  request,
  exportFilename,
  onExportBackup,
  onCancel,
}) => {
  useEffect(() => {
    if (!request) return;
    const onKeyDown = (e: KeyboardEvent) => {
      if (e.key === "Escape") {
        e.preventDefault();
        onCancel();
      }
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [request, onCancel]);

  if (!request) return null;

  const isDanger = request.tone !== "warn";

  return (
    <div
      className="fixed inset-0 z-[70] bg-black/65 backdrop-blur-[2px] flex items-center justify-center p-4"
      onClick={onCancel}
      role="dialog"
      aria-modal="true"
      aria-labelledby="confirm-dialog-title"
    >
      <div
        className="w-full max-w-md bg-[#131822] border border-[#2d374c] rounded-2xl shadow-2xl overflow-hidden"
        onClick={(e) => e.stopPropagation()}
      >
        <div className="px-4 py-3 border-b border-[#222a3a] flex items-center justify-between gap-2">
          <div className="flex items-center gap-2 min-w-0">
            <span
              className={`w-7 h-7 rounded-lg flex items-center justify-center shrink-0 ${
                isDanger
                  ? "bg-rose-500/15 text-rose-400 border border-rose-500/30"
                  : "bg-amber-500/15 text-amber-300 border border-amber-500/30"
              }`}
            >
              <AlertTriangle className="w-4 h-4" />
            </span>
            <h2
              id="confirm-dialog-title"
              className="text-[14px] font-semibold text-slate-100 truncate"
            >
              {request.title}
            </h2>
          </div>
          <button
            type="button"
            onClick={onCancel}
            aria-label="Cancel"
            className="p-1 rounded-md text-slate-500 hover:text-slate-200 hover:bg-[#1e2636]"
          >
            <X className="w-4 h-4" />
          </button>
        </div>

        <div className="px-4 py-3.5 text-[12.5px] leading-relaxed text-slate-300 space-y-2.5">
          <p>{request.description}</p>
          <p className="text-[11.5px] text-slate-500">
            This action clears undo history and cannot be undone.
          </p>
        </div>

        <div className="px-4 py-3 border-t border-[#222a3a] bg-[#0f131c] flex flex-wrap items-center justify-between gap-2">
          {request.showBackup && onExportBackup ? (
            <button
              type="button"
              onClick={onExportBackup}
              title={`Download a backup copy of ${exportFilename || "your current skin"}`}
              className="inline-flex items-center gap-1.5 px-2.5 py-1.5 rounded-lg bg-[#16202e] hover:bg-[#1e2b3e] border border-[#2b384e] text-slate-200 text-[12px] font-medium transition-colors"
            >
              <Download className="w-3.5 h-3.5 text-[#5ce0b8]" />
              <span>Export Backup</span>
            </button>
          ) : (
            <span />
          )}

          <div className="flex items-center gap-2 ml-auto">
            <button
              type="button"
              autoFocus
              onClick={onCancel}
              className="px-3 py-1.5 rounded-lg bg-[#19202e] hover:bg-[#232c3f] border border-[#2b3549] text-slate-200 text-[12px] font-medium transition-colors"
            >
              Cancel
            </button>
            <button
              type="button"
              onClick={async () => {
                const action = request.onConfirm;
                onCancel();
                await action();
              }}
              className={`px-3 py-1.5 rounded-lg border text-[12px] font-semibold transition-colors ${
                isDanger
                  ? "bg-rose-500/20 hover:bg-rose-500/30 border-rose-500/50 text-rose-200"
                  : "bg-amber-500/20 hover:bg-amber-500/30 border-amber-500/50 text-amber-200"
              }`}
            >
              {request.confirmLabel}
            </button>
          </div>
        </div>
      </div>
    </div>
  );
};
