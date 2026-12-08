import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { LoginSecurityPage } from "../LoginSecurityPage";
import { apiGet, apiPost } from "@/lib/api";
import { useAuthStore } from "@/stores/useAuthStore";
import { useLanguageStore } from "@/lib/i18n";
import type { LoginIp, LoginSecurity } from "@/hooks/useLoginSecurity";

const access = vi.hoisted(() => ({ allowed: true }));
vi.mock("@/integrations/useProviderAdminAccess", () => ({ useProviderAdminAccess: () => access.allowed }));
vi.mock("@/lib/api", () => ({ apiGet: vi.fn(), apiPost: vi.fn() }));
vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));

const root = "/integrations/franklymail/security";
const clients: QueryClient[] = [];
function mount() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false }, mutations: { retry: false } } });
  clients.push(client);
  return render(<QueryClientProvider client={client}><LoginSecurityPage /></QueryClientProvider>);
}
function row(overrides: Partial<LoginIp>): LoginIp {
  return {
    ip: "198.51.100.9", client_ip: "198.51.100.9", peer_ip: "172.28.0.9",
    country: "CH", region: "Vaud", city: "Lausanne", first_seen: Date.now(), last_seen: Date.now(),
    attempts: 8, failures: 5, successes: 0, limited: 2, banned_attempts: 1,
    last_outcome: "banned", last_status: 403, ban_until: 0, limited_until: null,
    ban_reason: "Repeated attempts", banned_by: "admin@example.com", ...overrides,
  };
}
beforeEach(() => {
  vi.resetAllMocks();
  access.allowed = true;
  useLanguageStore.setState({ language: "en" });
  useAuthStore.setState({ activeAccountId: "admin", accounts: [{ id: "admin", email: "admin@example.com", imapHost: "imap.example.com", smtpHost: "smtp.example.com", isAdmin: true }] });
  const data: LoginSecurity = {
    current_ip: "203.0.113.8", current_key: "203.0.113.8",
    activity: { rows: [row({}), row({ ip: "203.0.113.8", ban_until: null, country: null, city: null, region: null })], total: 2, blocked: 1, attempts: 16, failures: 10 },
  };
  vi.mocked(apiGet).mockResolvedValue(data);
  vi.mocked(apiPost).mockResolvedValue({ ok: true });
});
afterEach(() => { cleanup(); clients.splice(0).forEach(client => client.clear()); });

it("does not request security data for a non-administrator", () => {
  access.allowed = false;
  mount();
  expect(screen.getByRole("alert").textContent).toContain("Administrator access");
  expect(apiGet).not.toHaveBeenCalled();
});

it("shows real client and proxy addresses, counters and location, and protects the current IP", async () => {
  mount();
  const blocked = (await screen.findByText("198.51.100.9", { selector: "p" })).closest("tr")!;
  expect(within(blocked).getByText("Lausanne, Vaud, Switzerland")).toBeTruthy();
  expect(within(blocked).getByText("8")).toBeTruthy();
  expect(within(blocked).getByText("/ 5")).toBeTruthy();
  expect(within(blocked).getByText("172.28.0.9")).toBeTruthy();
  expect(within(blocked).getByText("Manually blocked")).toBeTruthy();
  expect(screen.getByText("Your current IP: 203.0.113.8")).toBeTruthy();
  const own = screen.getByText("Your IP").closest("tr")!;
  expect(within(own).getByText("Unknown location")).toBeTruthy();
  expect((within(own).getByRole("button", { name: "Block IP" }) as HTMLButtonElement).disabled).toBe(true);
});

it("unblocks with the active admin account and refreshes the activity", async () => {
  mount();
  fireEvent.click(await screen.findByRole("button", { name: "Unblock" }));
  await waitFor(() => expect(apiPost).toHaveBeenCalledExactlyOnceWith(`${root}/unblock`, { ip: "198.51.100.9" }, { accountId: "admin" }));
  await waitFor(() => expect(apiGet).toHaveBeenCalledTimes(2));
});

it.each([false, true])("submits a manual block and handles rejection=%s", async failure => {
  if (failure) vi.mocked(apiPost).mockRejectedValue(new Error("Enter a valid IPv4 or IPv6 address"));
  mount();
  fireEvent.click(screen.getByRole("button", { name: "Block an IP address" }));
  const dialog = screen.getByRole("dialog");
  fireEvent.change(within(dialog).getByLabelText("IP address"), { target: { value: "198.51.100.25" } });
  fireEvent.change(within(dialog).getByLabelText("Reason (optional)"), { target: { value: "Repeated failures" } });
  fireEvent.click(within(dialog).getByRole("button", { name: "Block IP" }));
  await waitFor(() => expect(apiPost).toHaveBeenCalledExactlyOnceWith(`${root}/ban`, { ip: "198.51.100.25", minutes: 60, reason: "Repeated failures" }, { accountId: "admin" }));
  if (failure) {
    expect((await within(dialog).findByRole("alert")).textContent).toContain("valid IPv4");
    expect((within(dialog).getByLabelText("IP address") as HTMLInputElement).value).toBe("198.51.100.25");
  } else {
    await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
  }
});

it("passes the blocked filter and IP search to the server", async () => {
  mount();
  await screen.findByText("Your IP");
  fireEvent.click(screen.getByRole("checkbox", { name: "Blocked only" }));
  await waitFor(() => expect(apiGet).toHaveBeenLastCalledWith(`${root}?search=&blocked=true&offset=0`, { accountId: "admin" }));
  fireEvent.change(screen.getByRole("textbox", { name: "Search IP addresses" }), { target: { value: "198.51" } });
  await waitFor(() => expect(apiGet).toHaveBeenLastCalledWith(`${root}?search=198.51&blocked=true&offset=0`, { accountId: "admin" }));
});
