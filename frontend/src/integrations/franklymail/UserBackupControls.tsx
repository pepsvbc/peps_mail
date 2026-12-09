"use client";

import { useRef, useState } from "react";
import { Dialog } from "radix-ui";
import { Download, Upload, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { useTranslation } from "@/lib/i18n";
import { downloadUserBackup, readUserBackup, useUserBackup, type ImportStatus, type UserBackup } from "./useUserBackup";

const labels: Record<ImportStatus, string> = {
  ready: "Will be added", imported: "Imported", unchanged: "Already configured",
  conflict: "Skipped: different personal address", protected: "Skipped: protected administrator",
  unknown_mailbox: "Skipped: mailbox unavailable",
};

export function UserBackupControls() {
  const { t } = useTranslation();
  const { exportFile, preview, apply } = useUserBackup();
  const [open, setOpen] = useState(false);
  const [backup, setBackup] = useState<UserBackup | null>(null);
  const [reading, setReading] = useState(false);
  const [error, setError] = useState("");
  const [exported, setExported] = useState<number | null>(null);
  const fileInput = useRef<HTMLInputElement>(null);
  const busy = reading || preview.isPending || apply.isPending || exportFile.isPending;
  const report = apply.data ?? preview.data;
  const ready = preview.data?.rows.filter(r => r.status === "ready").length ?? 0;
  async function readFile(file: File) {
    setBackup(null); setError(""); preview.reset(); apply.reset(); setReading(true);
    try {
      const data = await readUserBackup(file);
      await preview.mutateAsync(data);
      setBackup(data);
    } catch (e) { setError(e instanceof Error ? e.message : "Invalid or unsupported user backup"); }
    finally { setReading(false); }
  }
  function close() { if (!busy) setOpen(false); }
  return <>
    <Button variant="outline" size="sm" disabled={busy} onClick={async () => {
      setExported(null); setError("");
      try { const data = await exportFile.mutateAsync(); downloadUserBackup(data); setExported(data.users.length); }
      catch (e) { setError(e instanceof Error ? e.message : "Export failed"); }
    }}><Download className="size-4" />{t(exportFile.isPending ? "Exporting…" : "Export JSON")}</Button>
    <Button variant="outline" size="sm" disabled={busy} onClick={() => { setBackup(null); setError(""); preview.reset(); apply.reset(); setOpen(true); }}><Upload className="size-4" />{t("Import JSON")}</Button>
    {!open && error && <p role="alert" className="w-full text-sm text-destructive">{t(error)}</p>}
    {exported !== null && <p role="status" className="w-full text-sm text-muted-foreground">{t("{count} personal addresses exported. Keep this file private.", { count: exported })}</p>}
    <Dialog.Root open={open} onOpenChange={value => { if (!value) close(); }}>
      <Dialog.Portal>
        <Dialog.Overlay className="fixed inset-0 z-50 bg-black/40" />
        <Dialog.Content className="fixed left-1/2 top-1/2 z-50 flex max-h-[calc(100dvh-2rem)] w-[calc(100vw-2rem)] max-w-3xl -translate-x-1/2 -translate-y-1/2 flex-col rounded-xl border border-border bg-background shadow-xl">
          <div className="flex items-start justify-between gap-4 border-b border-border p-5">
            <div><Dialog.Title className="font-semibold">{t("Import user settings")}</Dialog.Title><Dialog.Description className="mt-2 text-sm text-muted-foreground">{t("Restore personal addresses and initial welcome status for existing mailboxes. Existing settings are preserved. No email is sent.")}</Dialog.Description></div>
            <Button variant="ghost" size="icon" disabled={busy} aria-label={t("Close")} onClick={close}><X className="size-4" /></Button>
          </div>
          <div className="space-y-4 overflow-y-auto p-5">
            <p className="text-sm text-muted-foreground">{t("Forwarding stays on FranklyMail and is not changed by this import. Passwords and reset links are not included.")}</p>
            <label className="block space-y-2 text-sm"><span>{t("Choose a JSON backup (max. 1 MB)")}</span>
              <input ref={fileInput} type="file" accept=".json,application/json" disabled={busy} onChange={e => { const file = e.target.files?.[0]; if (file) void readFile(file); e.target.value = ""; }} className="block w-full rounded-md border border-input p-2" />
            </label>
            {(reading || preview.isPending) && <p role="status">{t("Checking backup…")}</p>}
            {(error || apply.error) && <p role="alert" className="text-sm text-destructive">{t(error || apply.error!.message)}</p>}
            {report && <>
              {apply.isSuccess ? <p role="status" className="text-sm">{t("Import complete: {count} personal addresses added.", { count: report.rows.filter(r => r.status === "imported").length })}</p> : <p className="text-sm">{t("{count} personal addresses will be added. Review the recipients before importing.", { count: ready })}</p>}
              <div className="overflow-x-auto rounded-lg border border-border"><table className="w-full text-left text-sm">
                <thead className="border-b border-border bg-muted/40"><tr>{["Mailbox address", "Personal email", "Welcome on first sign-in", "Import status"].map(h => <th key={h} className="p-3 font-medium" scope="col">{t(h)}</th>)}</tr></thead>
                <tbody>{report.rows.map(row => <tr key={row.email} className="border-b border-border last:border-0"><td className="break-all p-3">{row.email}</td><td className="break-all p-3">{row.personal_email}</td><td className="p-3">{t(row.onboarding_pending ? "Yes" : "No")}</td><td className="p-3">{t(labels[row.status])}</td></tr>)}</tbody>
              </table></div>
            </>}
            <div className="flex justify-end gap-2"><Button variant="outline" disabled={busy} onClick={close}>{t("Close")}</Button><Button disabled={busy || !backup || ready === 0 || apply.isSuccess} onClick={() => { if (backup) apply.mutate(backup); }}>{t(apply.isPending ? "Importing…" : "Import missing addresses")}</Button></div>
          </div>
        </Dialog.Content>
      </Dialog.Portal>
    </Dialog.Root>
  </>;
}
