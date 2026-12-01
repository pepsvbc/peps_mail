"use client";

import Link from "next/link";
import { Dialog } from "radix-ui";
import { useIsMutating, useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { ExternalLink, X } from "lucide-react";
import { Button } from "@/components/ui/button";
import { apiGet, apiPost, apiPut } from "@/lib/api";
import { getLanguage, useTranslation } from "@/lib/i18n";
import { useAuthStore } from "@/stores/useAuthStore";
import { ROOT, useProviderAccount, type Settings } from "./hooks";

function OwnForwarding({ accountId }: { accountId: string }) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const key = ["franklymail", accountId, "own-settings"];
  const settings = useQuery({
    queryKey: key,
    queryFn: () => apiGet<Settings>(`${ROOT}/account/settings`, { accountId }),
    retry: false,
  });
  const change = useMutation({
    mutationKey: ["own-forwarding", accountId],
    mutationFn: (enabled: boolean) => {
      const data = settings.data!;
      return apiPut(`${ROOT}/account/forwarding`, {
        revision: data.revision,
        forwarding: { enabled, address: data.forwarding.address || data.recovery_email || "", keep_copy: true },
        language: getLanguage(),
      }, { accountId });
    },
    onSettled: () => queryClient.invalidateQueries({ queryKey: key }),
  });
  const data = settings.data;
  if (settings.isPending) return <p role="status" className="text-sm text-muted-foreground">{t("Loading forwarding settings…")}</p>;
  if (settings.error) return <div className="space-y-2">
    <p role="alert" className="text-sm">{t("Forwarding status could not be loaded.")}</p>
    <Button variant="outline" disabled={settings.isFetching} onClick={() => settings.refetch()}>{t("Try again")}</Button>
  </div>;
  if (!data) return null;
  if (data.externally_managed) return <p className="text-sm">{t("These mail rules are managed elsewhere. Contact your administrator to change forwarding.")}</p>;
  const destination = data.forwarding.address || data.recovery_email;
  return <div className="space-y-3 text-sm">
    {data.forwarding.enabled ? <>
      <p className="break-words">{t("Incoming messages are forwarded to {email}.", { email: data.forwarding.address })}</p>
      <p className="text-muted-foreground">{t(data.forwarding.keep_copy ? "A copy is kept in your club mailbox." : "No copy is kept in your club mailbox.")}</p>
    </> : <p>{t("Forwarding is off. Your messages stay in your club mailbox.")}</p>}
    {data.existing_rules && <p className="text-muted-foreground">{t("Other mail rules may also affect delivery.")}</p>}
    {(data.forwarding.enabled || destination) && <Button variant="outline" className="h-auto whitespace-normal" disabled={change.isPending || settings.isFetching} onClick={() => change.mutate(!data.forwarding.enabled)}>
        {t(change.isPending ? "Saving…" : data.forwarding.enabled ? "Turn off forwarding" : "Forward to my personal email")}
      </Button>}
    {change.error && <p role="alert">{change.error.message}</p>}
    <p className="text-muted-foreground">{t("You can change this anytime in Settings → Automatic forwarding.")}</p>
  </div>;
}

function SetupDialog({ accountId, email }: { accountId: string; email: string }) {
  const { t } = useTranslation();
  const queryClient = useQueryClient();
  const changingForwarding = useIsMutating({ mutationKey: ["own-forwarding", accountId] }) > 0;
  const finish = useMutation({
    mutationFn: () => apiPost(`${ROOT}/account/onboarding`, {}, { accountId }),
    onSuccess: () => {
      queryClient.setQueryData<Record<string, unknown>>(["franklymail", accountId, "account"], (data) => data ? { ...data, onboarding_pending: false } : data);
    },
  });
  const busy = finish.isPending || changingForwarding;
  function close() { if (!busy) finish.mutate(); }
  return <Dialog.Root open onOpenChange={(open) => { if (!open) close(); }}>
    <Dialog.Portal>
      <Dialog.Overlay className="fixed inset-0 z-50 bg-black/40" />
      <Dialog.Content className="fixed left-1/2 top-1/2 z-50 max-h-[calc(100dvh-2rem)] w-[calc(100vw-2rem)] max-w-lg -translate-x-1/2 -translate-y-1/2 overflow-y-auto rounded-xl border border-border bg-background p-6 shadow-xl">
        <div className="flex items-start justify-between gap-4">
          <div><Dialog.Title className="text-lg font-semibold">{t("Your mailbox is ready")}</Dialog.Title>
            <Dialog.Description className="mt-1 break-all text-sm text-muted-foreground">{email}</Dialog.Description></div>
          <Button size="icon" variant="ghost" disabled={busy} onClick={close} aria-label={t("Close")}><X className="size-4" /></Button>
        </div>
        <div className="mt-6 space-y-6">
          <section className="space-y-3"><h2 className="font-medium">{t("1. Where your messages arrive")}</h2><OwnForwarding accountId={accountId} /></section>
          <section className="space-y-3 border-t border-border pt-5">
            <h2 className="font-medium">{t("2. Set up your devices")}</h2>
            <p className="text-sm text-muted-foreground">{t("Add your club mailbox to your phone or computer to read and send mail wherever you are.")}</p>
            <Link href="/help" target="_blank" rel="noopener noreferrer" className="inline-flex items-center gap-2 text-sm font-medium text-primary underline underline-offset-4">{t("Set up my phone or computer")}<ExternalLink className="size-4" aria-hidden /></Link>
          </section>
          {finish.error && <p role="alert" className="text-sm">{finish.error.message}</p>}
          <Button className="w-full" disabled={busy} onClick={close}>{t(finish.isPending ? "Saving…" : "Start using mail")}</Button>
        </div>
      </Dialog.Content>
    </Dialog.Portal>
  </Dialog.Root>;
}

export function FirstLoginSetup() {
  const account = useAuthStore((state) => state.accounts.find((a) => a.id === state.activeAccountId));
  const access = useProviderAccount();
  if (!account || !access.data?.onboarding_pending) return null;
  return <SetupDialog key={account.id} accountId={account.id} email={account.email} />;
}

export function ForwardingSettings() {
  const { t } = useTranslation();
  const accountId = useAuthStore((state) => state.activeAccountId);
  const access = useProviderAccount();
  if (!accountId || !access.data?.change_password) return null;
  return <section id="settings-forwarding" className="space-y-3 py-8">
    <h2 className="text-base font-semibold">{t("Automatic forwarding")}</h2>
    <OwnForwarding key={accountId} accountId={accountId} />
  </section>;
}
