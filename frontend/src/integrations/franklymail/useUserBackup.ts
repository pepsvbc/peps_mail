"use client";

import { useMutation, useQueryClient } from "@tanstack/react-query";
import { apiGet, apiPost } from "@/lib/api";
import { useAuthStore } from "@/stores/useAuthStore";
import { ROOT } from "./hooks";

export interface BackupUser { email: string; personal_email: string; onboarding_pending: boolean }
export interface UserBackup { format: "peps-mail-users"; version: 1; exported_at: number; users: BackupUser[] }
export type ImportStatus = "ready" | "imported" | "unchanged" | "conflict" | "protected" | "unknown_mailbox";
export interface ImportReport { rows: (BackupUser & { status: ImportStatus })[] }

export function useUserBackup() {
  const account = useAuthStore(s => s.activeAccountId);
  const client = useQueryClient();
  const exportFile = useMutation({ mutationFn: () => apiGet<UserBackup>(`${ROOT}/users/export`, { accountId: account! }) });
  const preview = useMutation({ mutationFn: (backup: UserBackup) => apiPost<ImportReport>(`${ROOT}/users/import/preview`, { ...backup }, { accountId: account! }) });
  const apply = useMutation({
    mutationFn: (backup: UserBackup) => apiPost<ImportReport>(`${ROOT}/users/import`, { ...backup }, { accountId: account! }),
    onSettled: () => client.invalidateQueries({ queryKey: ["franklymail", account] }),
  });
  return { exportFile, preview, apply };
}

export async function readUserBackup(file: File): Promise<UserBackup> {
  if (file.size > 1024 * 1024) throw new Error("User backup must be smaller than 1 MB");
  let value: unknown;
  try { value = JSON.parse(await file.text()); }
  catch { throw new Error("Invalid or unsupported user backup"); }
  if (!value || typeof value !== "object") throw new Error("Invalid or unsupported user backup");
  const data = value as Record<string, unknown>;
  if (data.format !== "peps-mail-users" || data.version !== 1 || !Array.isArray(data.users) || data.users.length > 1000) {
    throw new Error("Invalid or unsupported user backup");
  }
  // The server validates every field, address and permission before preview and apply.
  return data as unknown as UserBackup;
}

export function downloadUserBackup(data: UserBackup) {
  const blob = new Blob([JSON.stringify(data, null, 2) + "\n"], { type: "application/json" });
  const url = URL.createObjectURL(blob);
  const link = document.createElement("a");
  link.href = url;
  link.download = `peps-mail-users-${new Date(data.exported_at * 1000).toISOString().slice(0, 10)}.json`;
  document.body.appendChild(link);
  link.click();
  link.remove();
  setTimeout(() => URL.revokeObjectURL(url), 1000);
}
