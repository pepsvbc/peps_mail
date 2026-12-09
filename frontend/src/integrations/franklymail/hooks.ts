"use client";

import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { apiGet, apiPost, apiPut } from "@/lib/api";
import { useAuthStore } from "@/stores/useAuthStore";
import { getLanguage, translate } from "@/lib/i18n";
import { toast } from "sonner";

export const ROOT = "/integrations/franklymail";
export interface Mailbox { id: string; address: string; protected?: boolean; forwarding_enabled?: boolean | null }
export interface Forwarding { enabled: boolean; address: string; keep_copy: boolean }
export interface Settings {
  forwarding: Forwarding;
  revision: string;
  existing_rules: boolean;
  externally_managed: boolean;
  recovery_email: string | null;
  onboarding_pending?: boolean;
  /** Another FranklyMail administrator's mailbox: read-only here. */
  protected?: boolean;
}
export function useProviderCapabilities() {
  return useQuery({
    queryKey: ["integration-capabilities"],
    queryFn: () => apiGet<{ franklymail: boolean; franklymail_recovery: boolean }>("/integrations/capabilities"),
    staleTime: 5 * 60_000, retry: false,
  });
}
export function useProviderAccount() {
  const account = useAuthStore((s) => s.activeAccountId);
  const capabilities = useProviderCapabilities();
  return useQuery({
    queryKey: ["franklymail", account, "account"],
    queryFn: () => apiGet<{ change_password: boolean; admin?: boolean; onboarding_pending?: boolean }>(`${ROOT}/account`, { accountId: account! }),
    enabled: !!account && capabilities.data?.franklymail === true,
    retry: false,
  });
}
export function useMailboxes() {
  const account = useAuthStore((s) => s.activeAccountId);
  return useQuery({
    queryKey: ["franklymail", account, "mailboxes"],
    queryFn: () => apiGet<{ mailboxes: Mailbox[]; domains: string[]; recovery_enabled: boolean }>(`${ROOT}/mailboxes`, { accountId: account! }),
    retry: false, refetchOnWindowFocus: false,
  });
}
export function useMailboxSettings(email: string) {
  const account = useAuthStore((s) => s.activeAccountId);
  return useQuery({
    queryKey: ["franklymail", account, email],
    queryFn: () => apiGet<Settings>(`${ROOT}/settings?email=${encodeURIComponent(email)}`, { accountId: account! }),
    enabled: !!email, retry: false, refetchOnWindowFocus: false,
  });
}
export function useFranklyMutation(path: string, method: "POST" | "PUT" = "POST") {
  const account = useAuthStore(s => s.activeAccountId);
  const queryClient = useQueryClient();
  return useMutation({
    mutationKey: ["franklymail", account, "admin-mutation"],
    mutationFn: (body: Record<string, unknown>) => {
      const localized = { ...body, language: getLanguage() };
      return method === "PUT" ? apiPut<{ forwarding_configured?: boolean; invitation_sent?: boolean }>(`${ROOT}${path}`, localized) : apiPost<{ forwarding_configured?: boolean; invitation_sent?: boolean }>(`${ROOT}${path}`, localized);
    },
    // Refetching may remount the mailbox editor; keep the outcome visible.
    onSuccess: (result, body) => {
      const invitationSent = result.invitation_sent ?? body.send_invitation !== false;
      if (result.forwarding_configured === false) {
        toast.warning(translate(invitationSent ? "Mailbox created and invitation sent, but forwarding could not be confirmed. Open Manage user to check it." : "Mailbox created without sending email, but forwarding could not be confirmed. Open Manage user to check it."), { duration: 12_000 });
      } else {
        toast.success(translate(path === "/settings" ? "User settings saved" : path === "/forwarding" ? "Forwarding saved on FranklyMail" : path === "/mailboxes" ? (invitationSent ? "Mailbox created and welcome email sent" : "Mailbox created without sending email") : path === "/invitations" ? "Invitation sent. It expires in 24 hours." : "Password link sent"));
      }
    },
    onError: (error) => toast.error(error.message),
    onSettled: async () => {
      await Promise.all([
        queryClient.invalidateQueries({ queryKey: ["franklymail"] }),
        queryClient.invalidateQueries({ queryKey: ["lists", "users"] }),
      ]);
    },
  });
}

export function useDeleteMailbox() {
  const account = useAuthStore((s) => s.activeAccountId);
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (body: { email: string; mailbox_id: string; confirmation: string }) =>
      apiPost(`${ROOT}/mailboxes/delete`, body, { accountId: account! }),
    onSuccess: (_data, body) => {
      const host = useAuthStore.getState().accounts.find((a) => a.id === account)?.imapHost;
      for (const saved of useAuthStore.getState().accounts) {
        if (saved.email.toLowerCase() === body.email.toLowerCase() && saved.imapHost.toLowerCase() === host?.toLowerCase()) {
          useAuthStore.getState().removeAccount(saved.id);
          queryClient.removeQueries({ queryKey: ["account-unread", saved.id], exact: true });
        }
      }
      toast.success(translate("User deleted. FranklyMail has kept the mailbox’s mail."));
    },
    onSettled: async () => {
      await Promise.all([
        queryClient.invalidateQueries({ queryKey: ["franklymail"] }),
        queryClient.invalidateQueries({ queryKey: ["lists", "users"] }),
      ]);
    },
  });
}
