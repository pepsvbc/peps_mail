"use client";

import { useTranslation } from "@/lib/i18n";
import { useState, type FormEvent } from "react";
import { Button } from "@/components/ui/button";
import { Input } from "@/components/ui/input";
import { Label } from "@/components/ui/label";
import { useMailboxSettings, useFranklyMutation, type Settings } from "./hooks";

function ErrorMessage({ error }: { error: Error | null }) {
  return error ? <p role="alert" className="text-sm text-destructive">{error.message}</p> : null;
}
function MailboxEditor({ email, settings, recoveryEnabled }: { email: string; settings: Settings; recoveryEnabled: boolean }) {
  const { t } = useTranslation();
  const [forward, setForward] = useState(settings.forwarding);
  const [personal, setPersonal] = useState(settings.recovery_email ?? "");
  const forwarding = useFranklyMutation("/forwarding", "PUT");
  const recovery = useFranklyMutation("/recovery");
  const invitation = useFranklyMutation("/invitations");
  const locked = settings.protected === true;
  function saveForward(e: FormEvent) {
    e.preventDefault();
    if (locked) return;
    forwarding.mutate({ email, revision: settings.revision, forwarding: forward });
  }
  return <div className="space-y-8">
    {locked && <p role="status" className="rounded-lg border border-border bg-muted/40 p-3 text-sm text-muted-foreground">{t("This is another administrator's mailbox. Only its owner can change its recovery address or forwarding.")}</p>}
    {settings.onboarding_pending && <section className="space-y-3">
      <h3 className="font-medium">{t("Welcome invitation")}</h3>
      <p className="text-sm text-muted-foreground">{t("Send a welcome email to {email} with a password link valid for 24 hours.", { email: settings.recovery_email ?? "" })}</p>
      <Button disabled={!recoveryEnabled || !settings.recovery_email || invitation.isPending || recovery.isPending || locked} onClick={() => invitation.mutate({ email })}>{invitation.isPending ? t("Sending…") : t("Send invitation")}</Button>
      {!recoveryEnabled && <p className="text-sm text-muted-foreground">{t("Set up email delivery before sending invitations.")}</p>}
      <ErrorMessage error={invitation.error} />
      {invitation.isSuccess && <p role="status" className="text-sm">{t("Invitation sent. It expires in 24 hours.")}</p>}
    </section>}
    <form className="space-y-3" onSubmit={(e) => { e.preventDefault(); if (!locked && recoveryEnabled) recovery.mutate({ email, personal_email: personal }); }}>
      <h3 className="font-medium">{t("Password recovery")}</h3>
      <p className="text-sm text-muted-foreground">{t("Check that this personal address belongs to the mailbox owner. Anyone with access to it can reset this mailbox’s password.")}</p>
      <Label htmlFor="frankly-personal">{t("Personal email")}</Label>
      <Input id="frankly-personal" type="email" required value={personal} readOnly={!recoveryEnabled} disabled={recovery.isPending || locked} onChange={(e) => setPersonal(e.target.value)} />
      {!settings.recovery_email && <p className="text-sm text-muted-foreground">{t("No personal address is saved on this installation.")}</p>}
      {recoveryEnabled ? <Button className="h-auto min-h-9 max-w-full whitespace-normal" disabled={recovery.isPending || locked}>{recovery.isPending ? t("Sending…") : t("Save address and send password link")}</Button> : <p className="text-sm text-muted-foreground">{t("Set up email delivery before sending password links.")}</p>}
      <ErrorMessage error={recovery.error} />
      {recovery.isSuccess && <p role="status" className="text-sm">{t("Password link sent. It expires in 15 minutes.")}</p>}
    </form>
    <form className="space-y-3" onSubmit={saveForward}>
      <h3 className="font-medium">{t("Automatic forwarding")}</h3>
      <p className="text-sm text-muted-foreground">{t("FranklyMail forwards future incoming messages, even when this app is offline.")}</p>
      {settings.existing_rules && <p className="text-sm text-amber-700 dark:text-amber-400">{t("Existing server rules run first and may stop forwarding or keep additional copies. Avoid editing rules in another client while saving here.")}</p>}
      {settings.externally_managed && <p role="alert" className="text-sm">{t("Agentic Inbox manages this mailbox’s rules. Edit them in FranklyMail.")}</p>}
      <fieldset disabled={forwarding.isPending || settings.externally_managed || locked} className="space-y-3">
        <label className="flex items-center gap-2 text-sm"><input type="checkbox" checked={forward.enabled} onChange={(e) => setForward({ ...forward, enabled: e.target.checked })} />{t("Enable forwarding")}</label>
        <Label htmlFor="frankly-destination">{t("Forward to")}</Label>
        <Input id="frankly-destination" type="email" required={forward.enabled} disabled={!forward.enabled} value={forward.address} onChange={(e) => setForward({ ...forward, address: e.target.value })} />
        <label className="flex items-center gap-2 text-sm"><input type="checkbox" checked={forward.keep_copy} disabled={!forward.enabled} onChange={(e) => setForward({ ...forward, keep_copy: e.target.checked })} />{t("Keep a copy in this mailbox")}</label>
        <Button>{forwarding.isPending ? t("Saving…") : t("Save forwarding")}</Button>
      </fieldset>
      <ErrorMessage error={forwarding.error} />
      {forwarding.isSuccess && <p role="status" className="text-sm">{t("Forwarding settings saved on FranklyMail.")}</p>}
    </form>
  </div>;
}
export function SelectedMailbox({ email, recoveryEnabled }: { email: string; recoveryEnabled: boolean }) {
  const { t } = useTranslation();
  const settings = useMailboxSettings(email);
  return <div className="space-y-4">
    <ErrorMessage error={settings.error} />
    <Button variant="outline" onClick={() => settings.refetch()} disabled={settings.isFetching}>{t("Refresh mailbox settings")}</Button>
    {settings.isPending && <p role="status">{t("Loading settings…")}</p>}
    {settings.data && <MailboxEditor key={`${email}:${settings.data.revision}:${settings.data.recovery_email}`} email={email} settings={settings.data} recoveryEnabled={recoveryEnabled} />}
  </div>;
}
