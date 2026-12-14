// SPDX-License-Identifier: GPL-3.0-or-later

export interface RemoteTemplateEntry {
  id: string;
  label: string;
  name: string;
  url: string;
}

export const REMOTE_TEMPLATES: RemoteTemplateEntry[] = [
  {
    id: "winamp_modern",
    label: "Winamp Modern 5.66 (.wal)",
    name: "Winamp Modern.wal",
    url: "https://raw.githubusercontent.com/captbaritone/webamp/master/packages/webamp-modern/assets/skins/WinampModern566.wal",
  },
  {
    id: "winamp_classic",
    label: "Winamp Classic (Original .wsz)",
    name: "Winamp Classic.wsz",
    url: "https://r2.webampskins.org/skins/5e4f10275dcb1fb211d4a8b4f1bda236.wsz",
  },
];

export function findRemoteTemplate(id?: string | null): RemoteTemplateEntry | undefined {
  if (!id) return undefined;
  const lc = id.trim().toLowerCase();
  return REMOTE_TEMPLATES.find((t) => t.id === lc);
}
