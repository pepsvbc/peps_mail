import { toast } from "sonner";
import { getLanguage, translate } from "@/lib/i18n";

import { useAuthStore } from "@/stores/useAuthStore";

const API_BASE = (process.env.NEXT_PUBLIC_BASE_PATH || "") + "/api";

interface ApiError {
  code?: string;
  message?: string;
  status?: number;
  accountId?: string;
}

interface ErrorResponse {
  error?: ApiError;
}

interface AccountsResponse {
  accounts: Array<{
    id: string;
    email: string;
    imapHost: string;
    smtpHost: string;
    isAdmin?: boolean;
  }>;
  browserSessionExpired?: boolean;
}

function localizeError(error: ApiError): string {
  const message = error.message ?? "An unexpected error occurred";
  if (getLanguage() !== "fr") return message;

  const translated = translate(message);
  if (translated !== message) return translated;

  // Only specific codes have a known meaning; preserve unknown server detail.
  if (error.code === "ACCOUNT_SESSION_EXPIRED") return translate("Account session expired");
  if (error.code === "DUPLICATE_ACCOUNT") return translate("This account is already logged in");
  if (error.code === "CSRF_REJECTED") return translate("Request rejected. Please reload the page and try again.");
  if (error.code === "SERVER_UNREACHABLE") {
    const summary = translate("Unable to reach the mail server");
    return error.message ? `${summary}: ${error.message}` : summary;
  }
  return message;
}

/**
 * Drop an account whose server session is no longer usable, tell the user,
 * and revoke the session server-side so nothing keeps using its password.
 */
export function signOutAccount(accountId: string, message: string): void {
  useAuthStore.getState().removeAccount(accountId);
  toast.error(message);
  fetch(`${API_BASE}/auth/accounts/${encodeURIComponent(accountId)}`, {
    method: "DELETE",
    headers: { "X-Requested-With": "XMLHttpRequest" },
    credentials: "same-origin",
  }).catch(() => {});
}

function handleAccountSessionExpired(error: ApiError): void {
  if (error.code === "ACCOUNT_SESSION_EXPIRED" && error.accountId) {
    signOutAccount(error.accountId, localizeError({ ...error, message: error.message ?? "Account session expired" }));
  }
}

async function parseErrorResponse(res: Response, handleSessionExpiry = true): Promise<Error> {
  const data: ErrorResponse = await res.json();
  const error = data.error ?? {};
  if (handleSessionExpiry) handleAccountSessionExpired(error);
  return new Error(localizeError(error));
}

function getActiveAccountHeader(accountId = useAuthStore.getState().activeAccountId): Record<string, string> {
  return accountId ? { "X-Active-Account": accountId } : {};
}

export async function fetchAccounts(): Promise<AccountsResponse> {
  const res = await fetch(`${API_BASE}/auth/accounts`, {
    credentials: "same-origin",
  });

  if (!res.ok) {
    throw await parseErrorResponse(res);
  }

  const data: AccountsResponse = await res.json();
  
  if (data.browserSessionExpired) {
    useAuthStore.getState().setAccounts([]);
  }
  
  return data;
}

export async function apiPost<T>(
  path: string,
  body: Record<string, unknown>,
  options: { accountId?: string } = {},
): Promise<T> {
  const res = await fetch(`${API_BASE}${path}`, {
    method: "POST",
    headers: {
      "Content-Type": "application/json",
      "X-Requested-With": "XMLHttpRequest",
      ...getActiveAccountHeader(options.accountId),
    },
    credentials: "same-origin",
    body: JSON.stringify(body),
  });

  if (!res.ok) {
    throw await parseErrorResponse(res);
  }

  return res.json();
}

export async function apiGet<T>(
  path: string,
  options: { accountId?: string; signal?: AbortSignal; handleSessionExpiry?: boolean } = {},
): Promise<T> {
  const res = await fetch(`${API_BASE}${path}`, {
    headers: {
      ...getActiveAccountHeader(options.accountId),
    },
    credentials: "same-origin",
    signal: options.signal,
  });

  if (!res.ok) {
    throw await parseErrorResponse(res, options.handleSessionExpiry);
  }

  return res.json();
}

export async function apiPatch<T>(
  path: string,
  body: Record<string, unknown>,
): Promise<T> {
  const res = await fetch(`${API_BASE}${path}`, {
    method: "PATCH",
    headers: {
      "Content-Type": "application/json",
      "X-Requested-With": "XMLHttpRequest",
      ...getActiveAccountHeader(),
    },
    credentials: "same-origin",
    body: JSON.stringify(body),
  });

  if (!res.ok) {
    throw await parseErrorResponse(res);
  }

  return res.json();
}

export async function apiPostFormData<T>(
  path: string,
  formData: FormData,
  options: { accountId?: string } = {},
): Promise<T> {
  const res = await fetch(`${API_BASE}${path}`, {
    method: "POST",
    headers: {
      "X-Requested-With": "XMLHttpRequest",
      ...getActiveAccountHeader(options.accountId),
    },
    credentials: "same-origin",
    body: formData,
  });

  if (!res.ok) {
    throw await parseErrorResponse(res);
  }

  return res.json();
}

export async function apiPut<T>(
  path: string,
  body: Record<string, unknown>,
  options: { accountId?: string } = {},
): Promise<T> {
  const res = await fetch(`${API_BASE}${path}`, {
    method: "PUT",
    headers: {
      "Content-Type": "application/json",
      "X-Requested-With": "XMLHttpRequest",
      ...getActiveAccountHeader(options.accountId),
    },
    credentials: "same-origin",
    body: JSON.stringify(body),
  });

  if (!res.ok) {
    throw await parseErrorResponse(res);
  }

  return res.json();
}

export async function apiDelete<T>(path: string, options: { accountId?: string } = {}): Promise<T> {
  const res = await fetch(`${API_BASE}${path}`, {
    method: "DELETE",
    headers: {
      "X-Requested-With": "XMLHttpRequest",
      ...getActiveAccountHeader(options.accountId),
    },
    credentials: "same-origin",
  });

  if (!res.ok) {
    throw await parseErrorResponse(res);
  }

  return res.json();
}

/** Download private attachment content for an explicitly selected account. */
export async function apiGetBlob(path: string, accountId: string): Promise<Blob> {
  const response = await fetch(`${API_BASE}${path}`, {
    headers: getActiveAccountHeader(accountId), credentials: "same-origin",
  });
  if (!response.ok) throw await parseErrorResponse(response);
  return response.blob();
}
