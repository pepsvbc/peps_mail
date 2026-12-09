const providerAccess = vi.hoisted(() => ({ enabled: false }));
vi.mock("@/integrations/useProviderAdminAccess", () => ({ useProviderAdminAccess: () => providerAccess.enabled }));
import { act, cleanup, fireEvent, render, screen, waitFor } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { AccountUnreadCount } from "@/hooks/useAccountUnreadCounts";
import { NavRail } from "../NavRail";
import { useAuthStore } from "@/stores/useAuthStore";
import { useUiStore } from "@/stores/useUiStore";
import { useLanguageStore } from "@/lib/i18n";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";

function renderRail() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false } } });
  return render(<NavRail />, { wrapper: ({ children }) => <QueryClientProvider client={client}>{children}</QueryClientProvider> });
}

const { counts } = vi.hoisted(() => ({ counts: {} as Record<string, AccountUnreadCount> }));
vi.mock("@/hooks/useAccountUnreadCounts", () => ({ useAccountUnreadCounts: () => counts }));
vi.mock("@/hooks/useDisplayPreferences", () => ({ useUpdateDisplayPreferences: () => ({ mutate: vi.fn() }) }));
vi.mock("next/navigation", () => ({ useRouter: () => ({ replace: vi.fn() }) }));

beforeEach(() => {
  providerAccess.enabled = false;
  useAuthStore.setState({
    accounts: ["a1", "a2"].map((id) => ({ id, email: `${id}@example.com`, imapHost: "imap.example.com", smtpHost: "smtp.example.com" })),
    activeAccountId: "a1",
  });
  useUiStore.setState({ theme: "light" });
  useLanguageStore.setState({ language: "en" });
  counts.a1 = { count: 3, isLoading: false, isError: false };
  counts.a2 = { count: 7, isLoading: false, isError: false };
});

afterEach(() => {
  cleanup();
  useAuthStore.setState({ accounts: [], activeAccountId: null });
  useLanguageStore.setState({ language: "en" });
});

describe("Mail navigation unread total", () => {
  it("returns to Inbox when the volleyball logo is clicked", () => {
    useUiStore.setState({ viewMode: "lists", activeFolder: "Sent", searchActive: true, searchQuery: "test", selectedMessageUid: 7 });
    renderRail();
    const logo = screen.getByRole("button", { name: "Go to inbox" });
    expect(logo.querySelector(".lucide-volleyball")).toBeTruthy();
    fireEvent.click(logo);
    expect(useUiStore.getState()).toMatchObject({ viewMode: "mail", activeFolder: "INBOX", searchActive: false, searchQuery: "", selectedMessageUid: null });
  });

  it("does not offer Contacts or Calendar navigation", () => {
    renderRail();
    expect(screen.queryByRole("button", { name: "Contacts" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Calendar" })).toBeNull();
  });

  it("opens the distribution lists page from the button under Mail", () => {
    useUiStore.setState({ viewMode: "mail" });
    renderRail();
    fireEvent.click(screen.getByRole("button", { name: "Distribution lists" }));
    expect(useUiStore.getState().viewMode).toBe("lists");
  });

  it("returns to the Inbox when Mail is selected", () => {
    useUiStore.setState({
      viewMode: "settings",
      activeFolder: "Sent",
      searchActive: true,
      searchQuery: "invoice",
    });
    renderRail();

    fireEvent.click(screen.getByRole("button", { name: "Mail — 10 unread messages in all inboxes" }));

    expect(useUiStore.getState()).toMatchObject({
      viewMode: "mail",
      activeFolder: "INBOX",
      searchActive: false,
      searchQuery: "",
    });
  });

  it("includes the active Inbox and keeps the same total when switching accounts", () => {
    renderRail();
    expect(screen.getByRole("button", { name: "Mail — 10 unread messages in all inboxes" }).textContent).toBe("10");
    act(() => useAuthStore.setState({ activeAccountId: "a2" }));
    expect(screen.getByRole("button", { name: "Mail — 10 unread messages in all inboxes" }).textContent).toBe("10");
    act(() => useLanguageStore.setState({ language: "fr" }));
    expect(screen.getByRole("button", { name: "Messagerie — 10 messages non lus dans toutes les boîtes de réception" }).textContent).toBe("10");
  });

  it("shows the active Inbox count when only one account is signed in", () => {
    useAuthStore.setState({ accounts: useAuthStore.getState().accounts.slice(0, 1) });
    renderRail();
    expect(screen.getByRole("button", { name: "Mail — 3 unread messages in all inboxes" }).textContent).toBe("3");
  });

  it("updates the badge when counts change and hides it when all Inboxes are read", () => {
    const { rerender } = renderRail();
    counts.a1.count = 0;
    counts.a2.count = 1;
    rerender(<NavRail />);
    expect(screen.getByRole("button", { name: "Mail — 1 unread message in all inboxes" }).textContent).toBe("1");
    counts.a2.count = 0;
    rerender(<NavRail />);
    expect(screen.getByRole("button", { name: "Mail" }).textContent).toBe("");
  });

  it("marks a partial total when an account count is unavailable", () => {
    counts.a2 = { count: undefined, isLoading: false, isError: true };
    renderRail();
    expect(screen.getByRole("button", { name: "Mail — at least 3 unread messages in all inboxes" }).textContent).toBe("3+");
  });

  it("caps the visible total at 99+ while retaining the full accessible count", () => {
    counts.a1.count = 100;
    renderRail();
    expect(screen.getByRole("button", { name: "Mail — 107 unread messages in all inboxes" }).textContent).toBe("99+");
  });
});

 it("shows Users only for an enabled administrator and opens the users view", () => {
    const { rerender } = renderRail();
    expect(screen.queryByRole("button", { name: "Users" })).toBeNull();
    expect(screen.queryByRole("button", { name: "Login security" })).toBeNull();
    providerAccess.enabled = true;
    rerender(<NavRail />);
    fireEvent.click(screen.getByRole("button", { name: "Users" }));
    expect(useUiStore.getState().viewMode).toBe("users");
    expect(screen.getByRole("button", { name: "Users" }).getAttribute("aria-current")).toBe("page");
    fireEvent.click(screen.getByRole("button", { name: "Login security" }));
    expect(useUiStore.getState().viewMode).toBe("security");
    expect(screen.getByRole("button", { name: "Distribution lists" }).querySelector(".lucide-mails")).toBeTruthy();
  });

 it.each(["lists", "users", "settings", "security", "mail"] as const)("switches accounts from the rail while staying in %s", async viewMode => {
    useUiStore.setState({ viewMode, effectiveAnimationMode: "off" });
    renderRail();
    fireEvent.click(screen.getByRole("button", { name: "Switch account: a1@example.com" }));
    fireEvent.click(screen.getByRole("button", { name: /a2@example.com/ }));
    await waitFor(() => expect(useAuthStore.getState().activeAccountId).toBe("a2"));
    expect(useUiStore.getState().viewMode).toBe(viewMode);
    expect(screen.getByRole("button", { name: "Switch account: a2@example.com" })).toBeTruthy();
  });
