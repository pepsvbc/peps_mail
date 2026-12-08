"use client";

import { useState, type FormEvent } from "react";
import { Dialog } from "radix-ui";
import { Ban, ShieldCheck, Search, RefreshCw, X, Unlock, ChevronLeft, ChevronRight } from "lucide-react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { SelectField } from "@/components/ui/select";
import { useTranslation } from "@/lib/i18n";
import { useProviderAdminAccess } from "@/integrations/useProviderAdminAccess";
import { useAuthStore } from "@/stores/useAuthStore";
import { useIpBlock, useLoginSecurity, type LoginIp } from "@/hooks/useLoginSecurity";

function BanDialog({ initialIp, onClose }: { initialIp: string; onClose: () => void }) {
  const { t } = useTranslation();
  const [ip, setIp] = useState(initialIp);
  const [duration, setDuration] = useState("60");
  const [reason, setReason] = useState("");
  const ban = useIpBlock("ban");
  function submit(event: FormEvent) {
    event.preventDefault();
    if (!ip.trim() || ban.isPending) return;
    ban.mutate({ ip: ip.trim(), minutes: duration === "forever" ? null : Number(duration), reason }, { onSuccess: onClose });
  }
  return <Dialog.Root open onOpenChange={open => { if (!open && !ban.isPending) onClose(); }}>
    <Dialog.Portal>
      <Dialog.Overlay className="fixed inset-0 z-50 bg-black/40" />
      <Dialog.Content className="fixed left-1/2 top-1/2 z-50 max-h-[calc(100dvh-2rem)] w-[calc(100vw-2rem)] max-w-md -translate-x-1/2 -translate-y-1/2 overflow-y-auto rounded-xl border border-border bg-background p-6 shadow-xl">
        <div className="flex items-start justify-between gap-4">
          <Dialog.Title className="text-lg font-semibold">{t("Block an IP address")}</Dialog.Title>
          <Dialog.Close disabled={ban.isPending} aria-label={t("Close")}><X className="size-4" /></Dialog.Close>
        </div>
        <Dialog.Description className="mt-2 text-sm text-muted-foreground">{t("Block new sign-ins from this address. Existing sessions stay connected. IPv6 blocks cover the address’s /64 network.")}</Dialog.Description>
        <form className="mt-5 space-y-4" onSubmit={submit}>
          <div className="space-y-2"><Label htmlFor="block-ip">{t("IP address")}</Label><Input id="block-ip" required maxLength={45} autoComplete="off" spellCheck={false} placeholder="203.0.113.10" value={ip} disabled={ban.isPending} onChange={e => setIp(e.target.value)} /></div>
          <div className="space-y-2"><Label htmlFor="block-duration">{t("Duration")}</Label><div className="rounded-md border border-input px-3"><SelectField id="block-duration" value={duration} disabled={ban.isPending} onValueChange={setDuration} options={[
            { value: "15", label: t("15 minutes") }, { value: "60", label: t("1 hour") }, { value: "1440", label: t("24 hours") }, { value: "10080", label: t("7 days") }, { value: "forever", label: t("Until unblocked") },
          ]} /></div></div>
          <div className="space-y-2"><Label htmlFor="block-reason">{t("Reason (optional)")}</Label><Input id="block-reason" maxLength={200} value={reason} disabled={ban.isPending} onChange={e => setReason(e.target.value)} /></div>
          {ban.error && <p role="alert" className="text-sm text-destructive">{ban.error.message}</p>}
          <div className="flex justify-end gap-2"><Button type="button" variant="outline" disabled={ban.isPending} onClick={onClose}>{t("Cancel")}</Button><Button variant="destructive" disabled={ban.isPending || !ip.trim()}>{t(ban.isPending ? "Saving…" : "Block IP")}</Button></div>
        </form>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}

const outcomes: Record<string, string> = { success: "Successful sign-in", invalid_credentials: "Wrong credentials", rate_limited: "Rate limited", banned: "Blocked sign-in", rejected: "Rejected request", error: "Server error" };

function SecurityView() {
  const { t, locale } = useTranslation();
  const [search, setSearch] = useState("");
  const [blocked, setBlocked] = useState(false);
  const [offset, setOffset] = useState(0);
  const [banIp, setBanIp] = useState<string | null>(null);
  const activity = useLoginSecurity(search.trim(), blocked, offset);
  const unblock = useIpBlock("unblock");
  const data = activity.data;
  const when = (time: number | null) => time === null ? "—" : new Date(time).toLocaleString(locale);
  const hasBan = (row: LoginIp) => row.ban_until !== null;
  const hasLimit = (row: LoginIp) => row.limited_until !== null;
  function location(row: LoginIp) {
    let country = row.country;
    if (country && /^[A-Z]{2}$/.test(country) && country !== "XX") {
      try { country = new Intl.DisplayNames([locale], { type: "region" }).of(country) ?? country; } catch { /* Keep the supplied country code. */ }
    }
    return [row.city, row.region, country].filter(Boolean).join(", ") || t("Unknown location");
  }
  return <div className="flex min-w-0 flex-1 flex-col overflow-hidden">
    <header className="border-b border-border px-4 py-4 sm:px-6"><div className="mx-auto flex max-w-6xl flex-wrap items-center justify-between gap-3">
      <div><h1 className="flex items-center gap-2 text-lg font-semibold"><ShieldCheck className="size-5" />{t("Login security")}</h1><p className="mt-1 text-sm text-muted-foreground">{t("Review sign-in attempts and manage IP blocks.")}</p></div>
      <Button onClick={() => setBanIp("")}><Ban className="size-4" />{t("Block an IP address")}</Button>
    </div></header>
    <div className="flex-1 overflow-y-auto p-4 sm:p-6"><div className="mx-auto max-w-6xl space-y-5">
      {data && <>
        <div className="grid grid-cols-1 gap-3 sm:grid-cols-3">{[
          [t("Currently blocked"), data.activity.blocked], [t("Sign-in attempts"), data.activity.attempts], [t("Wrong passwords"), data.activity.failures],
        ].map(([label, value]) => <div key={label} className="rounded-xl border border-border p-4"><p className="text-sm text-muted-foreground">{label}</p><p className="mt-1 text-2xl font-semibold tabular-nums">{value}</p></div>)}</div>
        <p className="text-sm text-muted-foreground">{t("Your current IP: {ip}", { ip: data.current_ip })}</p>
      </>}
      <div className="flex flex-wrap items-center gap-3">
        <div className="relative min-w-48 flex-1"><Search className="absolute left-3 top-2.5 size-4 text-muted-foreground" /><Input className="pl-9" aria-label={t("Search IP addresses")} placeholder={t("Search IP addresses")} maxLength={64} value={search} onChange={e => { setSearch(e.target.value); setOffset(0); }} /></div>
        <label className="flex items-center gap-2 text-sm"><input type="checkbox" checked={blocked} onChange={e => { setBlocked(e.target.checked); setOffset(0); }} />{t("Blocked only")}</label>
        <Button variant="outline" size="icon" disabled={activity.isFetching} onClick={() => activity.refetch()} aria-label={t("Refresh security activity")}><RefreshCw className={`size-4 ${activity.isFetching ? "animate-spin" : ""}`} /></Button>
      </div>
      {activity.isPending && <p role="status">{t("Loading...")}</p>}
      {activity.error && <p role="alert" className="text-sm text-destructive">{activity.error.message}</p>}
      {unblock.error && <p role="alert" className="text-sm text-destructive">{unblock.error.message}</p>}
      {data && <>
        <div className="overflow-x-auto rounded-xl border border-border"><table className="w-full text-left text-sm">
          <thead className="border-b border-border bg-muted/40 text-muted-foreground"><tr>{["IP address", "Location", "Attempts / failures", "Status", "Last attempt", "Actions"].map(label => <th key={label} scope="col" className="whitespace-nowrap px-4 py-3 font-medium">{t(label)}</th>)}</tr></thead>
          <tbody className="divide-y divide-border">{data.activity.rows.map(row => <tr key={row.ip} className="align-top">
            <td className="px-4 py-4"><p className="whitespace-nowrap font-mono text-xs font-medium">{row.ip}{row.ip.includes(":") ? "/64" : ""}</p>
              {row.ip === data.current_key && <span className="text-xs text-primary">{t("Your IP")}</span>}
              <details className="mt-2 min-w-40 text-xs text-muted-foreground"><summary className="cursor-pointer">{t("Details")}</summary><dl className="mt-2 space-y-2">
                <div><dt>{t("Last client IP")}</dt><dd className="break-all">{row.client_ip}</dd></div>
                <div><dt>{t("Proxy IP")}</dt><dd>{row.peer_ip || "—"}</dd></div>
                <div><dt>{t("First seen")}</dt><dd>{when(row.first_seen)}</dd></div>
                <div><dt>{t("Successful sign-ins")}</dt><dd>{row.successes}</dd></div>
                <div><dt>{t("Rate-limited attempts")}</dt><dd>{row.limited}</dd></div>
                <div><dt>{t("Blocked attempts")}</dt><dd>{row.banned_attempts}</dd></div>
                {row.banned_by && <div><dt>{t("Blocked by")}</dt><dd>{row.banned_by}</dd></div>}
              </dl></details>
            </td>
            <td className="min-w-40 px-4 py-4">{location(row)}</td>
            <td className="px-4 py-4 tabular-nums"><span className="font-semibold">{row.attempts}</span><span className="text-muted-foreground"> / {row.failures}</span></td>
            <td className="min-w-48 px-4 py-4"><span className={`inline-flex rounded-full px-2 py-1 text-xs font-medium ${hasBan(row) ? "bg-destructive/10 text-destructive" : hasLimit(row) ? "bg-amber-500/10 text-amber-700 dark:text-amber-400" : "bg-muted text-muted-foreground"}`}>{t(hasBan(row) ? "Manually blocked" : hasLimit(row) ? "Rate limited" : "Allowed")}</span>
              {hasBan(row) && <p className="mt-2 text-xs text-muted-foreground">{row.ban_until === 0 ? t("Until unblocked") : t("Until {date}", { date: when(row.ban_until) })}</p>}
              {!hasBan(row) && hasLimit(row) && <p className="mt-2 text-xs text-muted-foreground">{t("Until {date}", { date: when(row.limited_until) })}</p>}
              {hasBan(row) && row.ban_reason && <p className="mt-2 max-w-64 break-words text-xs">{row.ban_reason}</p>}
            </td>
            <td className="whitespace-nowrap px-4 py-4 text-xs">{when(row.last_seen)}{row.last_outcome && <p className="mt-1 text-muted-foreground">{t(outcomes[row.last_outcome] ?? row.last_outcome)} ({row.last_status})</p>}</td>
            <td className="px-4 py-4"><div className="flex gap-2">
              {(hasBan(row) || hasLimit(row)) && <Button size="sm" variant="outline" disabled={unblock.isPending} onClick={() => unblock.mutate({ ip: row.ip }, { onSuccess: () => setOffset(0) })}><Unlock className="size-3.5" />{t("Unblock")}</Button>}
              {!hasBan(row) && <Button size="sm" variant="outline" disabled={row.ip === data.current_key} onClick={() => setBanIp(row.ip)}><Ban className="size-3.5" />{t("Block IP")}</Button>}
            </div></td>
          </tr>)}</tbody>
        </table>{!data.activity.rows.length && <p className="p-8 text-center text-sm text-muted-foreground">{t(blocked ? "No blocked IP addresses." : "No matching sign-in activity yet.")}</p>}</div>
        <div className="flex items-center justify-between gap-3 text-sm"><p className="text-muted-foreground">{t("{count} matching addresses", { count: data.activity.total })}</p><div className="flex gap-2"><Button variant="outline" size="sm" disabled={offset === 0 || activity.isFetching} onClick={() => setOffset(Math.max(0, offset - 50))}><ChevronLeft className="size-4" />{t("Previous")}</Button><Button variant="outline" size="sm" disabled={offset + 50 >= data.activity.total || activity.isFetching} onClick={() => setOffset(offset + 50)}>{t("Next")}<ChevronRight className="size-4" /></Button></div></div>
      </>}
      <div className="space-y-2 text-xs leading-relaxed text-muted-foreground">
        <p>{t("Counters cover activity since each address was first seen. Inactive entries expire after 30 days; the most recent 10,000 and active blocks are retained.")}</p>
        <p>{t("Location is approximate and supplied by Cloudflare. Enable Add visitor location headers to include city and region. Missing locations are shown as unknown.")}</p>
        <p>{t("Blocks apply to new sign-ins in this app. Existing sessions and direct IMAP/SMTP connections are unaffected. IPv6 addresses share a /64 limit.")}</p>
      </div>
    </div></div>
    {banIp !== null && <BanDialog initialIp={banIp} onClose={() => { setBanIp(null); setOffset(0); }} />}
  </div>;
}

export function LoginSecurityPage() {
  const { t } = useTranslation();
  const allowed = useProviderAdminAccess();
  const account = useAuthStore(s => s.activeAccountId);
  return allowed ? <SecurityView key={account} /> : <p role="alert" className="p-6 text-sm text-muted-foreground">{t("Administrator access is required.")}</p>;
}
