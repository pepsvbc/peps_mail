"use client";

import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { apiGet, apiPost } from "@/lib/api";
import { useAuthStore } from "@/stores/useAuthStore";
import { ROOT } from "@/integrations/franklymail/hooks";
import { translate } from "@/lib/i18n";
import { toast } from "sonner";

export interface LoginIp {
  ip: string; client_ip: string; peer_ip: string;
  country: string | null; region: string | null; city: string | null;
  first_seen: number; last_seen: number | null;
  attempts: number; successes: number; failures: number; limited: number; banned_attempts: number;
  last_outcome: string | null; last_status: number | null;
  ban_until: number | null; limited_until: number | null;
  ban_reason: string; banned_by: string | null;
}
export interface LoginSecurity {
  current_ip: string; current_key: string;
  activity: { rows: LoginIp[]; total: number; blocked: number; attempts: number; failures: number };
}
export function useLoginSecurity(search: string, blocked: boolean, offset: number) {
  const account = useAuthStore(s => s.activeAccountId);
  return useQuery({
    queryKey: ["login-security", account, search, blocked, offset],
    queryFn: () => apiGet<LoginSecurity>(`${ROOT}/security?${new URLSearchParams({ search, blocked: String(blocked), offset: String(offset) })}`, { accountId: account! }),
    enabled: !!account, refetchInterval: 10_000, retry: false,
  });
}
export function useIpBlock(action: "ban" | "unblock") {
  const account = useAuthStore(s => s.activeAccountId);
  const client = useQueryClient();
  return useMutation({
    mutationFn: (body: { ip: string; minutes?: number | null; reason?: string }) => apiPost(`${ROOT}/security/${action}`, body, { accountId: account! }),
    onSuccess: () => toast.success(translate(action === "ban" ? "IP address blocked" : "IP address unblocked")),
    onError: (error) => toast.error(error.message),
    onSettled: () => client.invalidateQueries({ queryKey: ["login-security", account] }),
  });
}
