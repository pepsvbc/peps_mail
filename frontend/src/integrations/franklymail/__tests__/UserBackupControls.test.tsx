import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import { UserBackupControls } from "../UserBackupControls";
import { apiGet, apiPost } from "@/lib/api";
import { useAuthStore } from "@/stores/useAuthStore";
import { useLanguageStore } from "@/lib/i18n";

vi.mock("@/lib/api", () => ({ apiGet: vi.fn(), apiPost: vi.fn() }));
const row = { email: "member@example.com", personal_email: "personal@example.org", onboarding_pending: true };
const backup = { format: "peps-mail-users", version: 1, exported_at: 1796800000, users: [row] };
const root = "/integrations/franklymail/users";
const clients: QueryClient[] = [];
function mount() {
  const client = new QueryClient({ defaultOptions: { queries: { retry: false }, mutations: { retry: false } } });
  clients.push(client);
  return render(<QueryClientProvider client={client}><UserBackupControls /></QueryClientProvider>);
}
function choose(data: unknown = backup, size?: number) {
  const text = typeof data === "string" ? data : JSON.stringify(data);
  const file = new File([text], "backup.json", { type: "application/json" });
  Object.defineProperty(file, "text", { value: async () => text });
  if (size) Object.defineProperty(file, "size", { value: size });
  fireEvent.change(screen.getByLabelText("Choose a JSON backup (max. 1 MB)"), { target: { files: [file] } });
}
beforeEach(() => {
  vi.resetAllMocks();
  useLanguageStore.setState({ language: "en" });
  useAuthStore.setState({ activeAccountId: "admin" });
  vi.mocked(apiGet).mockResolvedValue(backup);
  vi.mocked(apiPost).mockImplementation(async path => ({ rows: [{ ...row, status: path.endsWith("/preview") ? "ready" : "imported" }] }));
});
afterEach(() => { cleanup(); clients.splice(0).forEach(c => c.clear()); vi.restoreAllMocks(); vi.unstubAllGlobals(); });

it("downloads a versioned JSON file using the active administrator account", async () => {
  const create = vi.fn(() => "blob:backup");
  const revoke = vi.fn();
  vi.stubGlobal("URL", class extends URL { static createObjectURL = create; static revokeObjectURL = revoke; });
  const click = vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(() => {});
  mount();
  fireEvent.click(screen.getByRole("button", { name: "Export JSON" }));
  await screen.findByText("1 user settings exported. Keep this file private.");
  expect(apiGet).toHaveBeenCalledExactlyOnceWith(`${root}/export`, { accountId: "admin" });
  expect(create).toHaveBeenCalledOnce();
  expect((create.mock.calls[0] as unknown[])[0]).toBeInstanceOf(Blob);
  expect(click).toHaveBeenCalledOnce();
  expect(apiPost).not.toHaveBeenCalled();
});

it("previews without importing, then requires the explicit import button", async () => {
  mount();
  fireEvent.click(screen.getByRole("button", { name: "Import JSON" }));
  choose();
  await screen.findByText("Will be added");
  expect(screen.getByText("personal@example.org")).toBeTruthy();
  expect(apiPost).toHaveBeenCalledExactlyOnceWith(`${root}/import/preview`, backup, { accountId: "admin" });
  fireEvent.click(screen.getByRole("button", { name: "Restore settings" }));
  await screen.findByText("Import complete: 1 users updated. Check each result below.");
  expect(apiPost).toHaveBeenLastCalledWith(`${root}/import`, backup, { accountId: "admin" });
  expect((screen.getByRole("button", { name: "Restore settings" }) as HTMLButtonElement).disabled).toBe(true);
});

it.each(["not json", { ...backup, version: 3 }])("rejects unsupported files without sending them to the server", async data => {
  mount();
  fireEvent.click(screen.getByRole("button", { name: "Import JSON" }));
  choose(data);
  expect((await screen.findByRole("alert")).textContent).toBe("Invalid or unsupported user backup");
  expect(apiPost).not.toHaveBeenCalled();
});

it("rejects oversized files and discards a previous valid preview", async () => {
  mount();
  fireEvent.click(screen.getByRole("button", { name: "Import JSON" }));
  choose();
  await screen.findByText("Will be added");
  choose(backup, 1024 * 1024 + 1);
  expect((await screen.findByRole("alert")).textContent).toContain("smaller than 1 MB");
  expect((screen.getByRole("button", { name: "Restore settings" }) as HTMLButtonElement).disabled).toBe(true);
  expect(apiPost).toHaveBeenCalledTimes(1);
});

it("shows conflicts without enabling import when nothing can be added", async () => {
  vi.mocked(apiPost).mockResolvedValue({ rows: [{ ...row, status: "conflict" }] });
  mount();
  fireEvent.click(screen.getByRole("button", { name: "Import JSON" }));
  choose();
  await screen.findByText("Skipped: different personal address");
  expect((screen.getByRole("button", { name: "Restore settings" }) as HTMLButtonElement).disabled).toBe(true);
});

it("reports a server failure and leaves the preview available for retry", async () => {
  vi.mocked(apiPost).mockImplementation(async path => {
    if (path.endsWith("/preview")) return { rows: [{ ...row, status: "ready" }] };
    throw new Error("Import unavailable");
  });
  mount();
  fireEvent.click(screen.getByRole("button", { name: "Import JSON" }));
  choose();
  await screen.findByText("Will be added");
  fireEvent.click(screen.getByRole("button", { name: "Restore settings" }));
  await waitFor(() => expect(within(screen.getByRole("dialog")).getByRole("alert").textContent).toBe("Import unavailable"));
  expect((screen.getByRole("button", { name: "Restore settings" }) as HTMLButtonElement).disabled).toBe(false);
});

it("previews version 2 forwarding and restores it even when the personal address is unchanged", async () => {
  const user = { ...row, forwarding: { enabled: true, address: "forward@example.org", keep_copy: false } };
  const file = { ...backup, version: 2, users: [user] };
  vi.mocked(apiPost).mockImplementation(async path => ({ rows: [{ ...user, forwarding_revision: "reviewed-revision", status: "unchanged", forwarding_status: path.endsWith("/preview") ? "ready" : "imported" }] }));
  mount();
  fireEvent.click(screen.getByRole("button", { name: "Import JSON" }));
  choose(file);
  await screen.findByText("Will be restored");
  expect(screen.getByText("forward@example.org")).toBeTruthy();
  expect(screen.getByText("Keep a copy in this mailbox: No")).toBeTruthy();
  expect(apiPost).toHaveBeenCalledExactlyOnceWith(`${root}/import/preview`, file, { accountId: "admin" });
  fireEvent.click(screen.getByRole("button", { name: "Restore settings" }));
  await screen.findByText("Restored");
  expect(apiPost).toHaveBeenLastCalledWith(`${root}/import`, { ...file, users: [{ ...user, forwarding_revision: "reviewed-revision" }] }, { accountId: "admin" });
});

it("shows an explicit disabled forwarding state before restoration", async () => {
  const user = { ...row, forwarding: { enabled: false, address: "", keep_copy: true } };
  vi.mocked(apiPost).mockResolvedValue({ rows: [{ ...user, status: "unchanged", forwarding_status: "ready", forwarding_revision: "current" }] });
  mount();
  fireEvent.click(screen.getByRole("button", { name: "Import JSON" }));
  choose({ ...backup, version: 2, users: [user] });
  await screen.findByText("Forwarding disabled");
  expect(screen.getByText("Will be restored")).toBeTruthy();
  expect((screen.getByRole("button", { name: "Restore settings" }) as HTMLButtonElement).disabled).toBe(false);
  expect(apiPost).toHaveBeenCalledTimes(1);
});

it("reports a partial forwarding failure and obtains a fresh preview before retrying", async () => {
  const user = { ...row, forwarding: { enabled: true, address: "forward@example.org", keep_copy: true } };
  vi.mocked(apiPost).mockImplementation(async path => ({ rows: [{ ...user, status: path.endsWith("/preview") ? "unchanged" : "imported", forwarding_status: path.endsWith("/preview") ? "ready" : "failed", forwarding_revision: "fresh" }] }));
  mount();
  fireEvent.click(screen.getByRole("button", { name: "Import JSON" }));
  choose({ ...backup, version: 2, users: [user] });
  await screen.findByText("Will be restored");
  fireEvent.click(screen.getByRole("button", { name: "Restore settings" }));
  await screen.findByText("Forwarding could not be confirmed; preview again");
  expect(screen.getByText("Imported")).toBeTruthy();
  fireEvent.click(screen.getByRole("button", { name: "Check backup again" }));
  await screen.findByText("Will be restored");
  expect(apiPost).toHaveBeenCalledTimes(3);
  expect((screen.getByRole("button", { name: "Restore settings" }) as HTMLButtonElement).disabled).toBe(false);
});

it("warns when exported forwarding is unknown instead of describing it as disabled", async () => {
  vi.mocked(apiGet).mockResolvedValue({ ...backup, version: 2, users: [{ ...row, forwarding: null }] });
  vi.stubGlobal("URL", class extends URL { static createObjectURL = vi.fn(() => "blob:backup"); static revokeObjectURL = vi.fn(); });
  vi.spyOn(HTMLAnchorElement.prototype, "click").mockImplementation(() => {});
  mount();
  fireEvent.click(screen.getByRole("button", { name: "Export JSON" }));
  await screen.findByText("Some forwarding settings could not be exported. They are marked null and will be left unchanged on import.");
});
