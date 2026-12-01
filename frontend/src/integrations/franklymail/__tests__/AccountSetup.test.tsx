import { cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { FirstLoginSetup } from "../AccountSetup";
import { apiGet, apiPost, apiPut } from "@/lib/api";
import { useAuthStore } from "@/stores/useAuthStore";
import { useLanguageStore } from "@/lib/i18n";

vi.mock("@/lib/api", () => ({ apiGet: vi.fn(), apiPost: vi.fn(), apiPut: vi.fn() }));
let pending: boolean;
let forwarding: boolean;
function mount() {
  return render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false }, mutations: { retry: false } } })}><FirstLoginSetup /></QueryClientProvider>);
}
beforeEach(() => {
  vi.resetAllMocks();
  pending = true;
  forwarding = true;
  useLanguageStore.setState({ language: "en" });
  useAuthStore.setState({ activeAccountId: "member", accounts: [{ id: "member", email: "member@example.com", imapHost: "imap.example.com", smtpHost: "smtp.example.com" }] });
  vi.mocked(apiGet).mockImplementation(async (path) => path.endsWith("/capabilities") ? { franklymail: true } : path.endsWith("/account") ? {
    change_password: true, onboarding_pending: pending,
  } : { forwarding: { enabled: forwarding, address: forwarding ? "personal@example.org" : "", keep_copy: true }, revision: "revision", recovery_email: "personal@example.org" });
  vi.mocked(apiPut).mockImplementation(async () => { forwarding = false; return { ok: true }; });
  vi.mocked(apiPost).mockImplementation(async () => { pending = false; return { ok: true }; });
});
afterEach(cleanup);

describe("first sign-in setup", () => {
  it("shows current forwarding, turns it off for the active account, and saves dismissal", async () => {
    mount();
    await screen.findByText("Incoming messages are forwarded to personal@example.org.");
    expect(screen.getByRole("link", { name: "Set up my phone or computer" }).getAttribute("href")).toBe("/help");
    expect(apiPost).not.toHaveBeenCalled();
    fireEvent.click(screen.getByRole("button", { name: "Turn off forwarding" }));
    await screen.findByText("Forwarding is off. Your messages stay in your club mailbox.");
    expect(apiPut).toHaveBeenCalledExactlyOnceWith("/integrations/franklymail/account/forwarding", {
      revision: "revision", forwarding: { enabled: false, address: "personal@example.org", keep_copy: true }, language: "en",
    }, { accountId: "member" });
    fireEvent.click(screen.getByRole("button", { name: "Start using mail" }));
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    expect(apiPost).toHaveBeenCalledExactlyOnceWith("/integrations/franklymail/account/onboarding", {}, { accountId: "member" });
  });

  it("does not claim forwarding is off or dismiss the notice when saving fails", async () => {
    vi.mocked(apiPut).mockRejectedValue(new Error("Could not save forwarding"));
    vi.mocked(apiPost).mockRejectedValue(new Error("Could not save setup"));
    mount();
    fireEvent.click(await screen.findByRole("button", { name: "Turn off forwarding" }));
    await screen.findByText("Could not save forwarding");
    expect(screen.getByText("Incoming messages are forwarded to personal@example.org.")).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Start using mail" }));
    await screen.findByText("Could not save setup");
    expect(screen.getByRole("dialog")).toBeTruthy();
  });

  it("does not reopen completed onboarding or load private settings", async () => {
    pending = false;
    mount();
    await waitFor(() => expect(apiGet).toHaveBeenCalledWith("/integrations/franklymail/account", { accountId: "member" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(vi.mocked(apiGet).mock.calls.some(([path]) => path.endsWith("/account/settings"))).toBe(false);
  });

  it("shows the first-login steps in French without claiming disabled forwarding is enabled", async () => {
    useLanguageStore.setState({ language: "fr" });
    forwarding = false;
    mount();
    await screen.findByRole("dialog", { name: "Votre messagerie est prête" });
    await screen.findByText("Le transfert est désactivé. Vos messages restent dans votre boîte mail du club.");
    expect(screen.getByRole("link", { name: "Configurer mon téléphone ou mon ordinateur" })).toBeTruthy();
  });
});
