"use client";

import { useMutation, useQuery, useQueryClient } from "@tanstack/react-query";
import { apiDelete, apiGet, apiPost, apiPut } from "@/lib/api";
import { selectActiveIsAdmin, useAuthStore } from "@/stores/useAuthStore";
import type {
  CreateListRequest,
  DistributionList,
  ListUser,
  UpdateListRequest,
} from "@/types/list";

/** Whether the active account may create shared lists and manage access. */
export function useIsAdmin(): boolean {
  return useAuthStore(selectActiveIsAdmin);
}

/** All distribution lists visible to the active account, sorted by name. */
export function useLists() {
  const accountId = useAuthStore(s => s.activeAccountId);
  return useQuery({
    queryKey: ["lists", accountId],
    queryFn: async () => {
      const res = await apiGet<{ lists: DistributionList[] }>("/lists", { accountId: accountId! });
      return res.lists;
    },
    staleTime: 60_000,
    enabled: !!accountId,
  });
}

export function useCreateList() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (data: CreateListRequest) =>
      apiPost<DistributionList>("/lists", data as unknown as Record<string, unknown>),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: ["lists"] });
    },
  });
}

export function useUpdateList() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: ({ id, data }: { id: string; data: UpdateListRequest }) =>
      apiPut<DistributionList>(`/lists/${encodeURIComponent(id)}`, data as unknown as Record<string, unknown>),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: ["lists"] });
    },
  });
}

export function useDeleteList() {
  const queryClient = useQueryClient();
  return useMutation({
    mutationFn: (id: string) =>
      apiDelete<{ status: string }>(`/lists/${encodeURIComponent(id)}`),
    onSuccess: () => {
      queryClient.invalidateQueries({ queryKey: ["lists"] });
    },
  });
}

/** Club mailboxes for sharing: live provider directory, or known sign-ins on generic servers. */
export function useListUsers() {
  const isAdmin = useIsAdmin();
  const accountId = useAuthStore((state) => state.activeAccountId);
  return useQuery({
    queryKey: ["lists", "users", accountId],
    queryFn: async () => {
      const capabilities = await apiGet<{ franklymail: boolean }>("/integrations/capabilities");
      const path = capabilities.franklymail ? "/integrations/franklymail/list-users" : "/lists/users";
      const res = await apiGet<{ users: ListUser[] }>(path, { accountId: accountId! });
      return res.users;
    },
    enabled: isAdmin,
    staleTime: 60_000,
  });
}
