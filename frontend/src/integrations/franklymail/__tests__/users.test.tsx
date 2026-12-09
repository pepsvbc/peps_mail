import { cleanup, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { QueryClient, QueryClientProvider } from "@tanstack/react-query";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { AdminSettings } from "../AdminSettings";
import { apiGet, apiPost, apiPut } from "@/lib/api";
import { useAuthStore } from "@/stores/useAuthStore";
import { toast } from "sonner";
import { useLanguageStore } from "@/lib/i18n";

vi.mock("sonner", () => ({ toast: { success: vi.fn(), warning: vi.fn(), error: vi.fn() } }));
vi.mock("@/lib/api", () => ({ apiGet: vi.fn(), apiPost: vi.fn(), apiPut: vi.fn() }));
let recoveryEnabled = true;
function mount() {
  return render(<QueryClientProvider client={new QueryClient({ defaultOptions: { queries: { retry: false }, mutations: { retry: false } } })}><AdminSettings /></QueryClientProvider>);
}
beforeEach(() => {
  vi.resetAllMocks();
  recoveryEnabled = true;
  useLanguageStore.setState({ language: "en" });
  useAuthStore.setState({ activeAccountId: "admin", accounts: [{ id: "admin", email: "admin@example.com", imapHost: "imap.example.com", smtpHost: "smtp.example.com", isAdmin: true }] });
  vi.mocked(apiGet).mockImplementation(async (path) => path.includes("/settings?") ? {
    forwarding: { enabled: false, address: "", keep_copy: true }, revision: "revision", existing_rules: false, externally_managed: false, recovery_email: "personal@elsewhere.org",
  } : { mailboxes: [{ id: "1", address: "alice@example.com" }, { id: "2", address: "bob@example.com" }], domains: ["example.com"], recovery_enabled: recoveryEnabled });
  vi.mocked(apiPost).mockResolvedValue({ ok: true });
  vi.mocked(apiPut).mockResolvedValue({ ok: true });
});
afterEach(cleanup);

describe("user management", () => {
  it("shows enabled, disabled and unknown forwarding before opening a user", async () => {
    vi.mocked(apiGet).mockResolvedValue({ mailboxes: [
      { id: "1", address: "on@example.com", forwarding_enabled: true },
      { id: "2", address: "off@example.com", forwarding_enabled: false },
      { id: "3", address: "unknown@example.com", forwarding_enabled: null },
    ], domains: ["example.com"], recovery_enabled: true });
    mount();
    const on = await screen.findByRole("button", { name: "Manage on@example.com" });
    expect(within(on).getByRole("img", { name: "Forwarding enabled" }).className).toContain("text-violet-600");
    expect(within(screen.getByRole("button", { name: "Manage off@example.com" })).getByRole("img", { name: "Forwarding disabled" }).className).toContain("text-muted-foreground");
    expect(within(screen.getByRole("button", { name: "Manage unknown@example.com" })).getByRole("img", { name: "Forwarding status unknown" })).toBeTruthy();
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it("saves personal address and forwarding together without sending an invitation or reset link", async () => {
    recoveryEnabled = false;
    mount();
    fireEvent.click(await screen.findByRole("button", { name: "Manage alice@example.com" }));
    const dialog = screen.getByRole("dialog");
    const personal = await within(dialog).findByLabelText("Personal email");
    expect((within(dialog).getByRole("button", { name: "Save user settings" }) as HTMLButtonElement).disabled).toBe(true);
    fireEvent.change(personal, { target: { value: "new@example.org" } });
    fireEvent.click(within(dialog).getByRole("checkbox", { name: "Enable forwarding" }));
    fireEvent.change(within(dialog).getByLabelText("Forward to"), { target: { value: "new@example.org" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Save user settings" }));
    await waitFor(() => expect(apiPut).toHaveBeenCalledExactlyOnceWith("/integrations/franklymail/settings", {
      email: "alice@example.com", revision: "revision", expected_recovery_email: "personal@elsewhere.org", personal_email: "new@example.org",
      forwarding: { enabled: true, address: "new@example.org", keep_copy: true }, language: "en",
    }));
    expect(apiPost).not.toHaveBeenCalled();
    await waitFor(() => expect(toast.success).toHaveBeenCalledWith("User settings saved"));
    expect(apiGet).toHaveBeenCalledWith("/integrations/franklymail/mailboxes", { accountId: "admin" });
  });

  it("keeps edits and reports an unsuccessful save", async () => {
    vi.mocked(apiPut).mockRejectedValue(new Error("Server rules changed. Refresh settings before saving."));
    mount();
    fireEvent.click(await screen.findByRole("button", { name: "Manage alice@example.com" }));
    const input = await screen.findByLabelText("Personal email");
    fireEvent.change(input, { target: { value: "new@example.org" } });
    fireEvent.click(screen.getByRole("button", { name: "Save user settings" }));
    expect((await screen.findByRole("alert")).textContent).toContain("Server rules changed");
    expect((input as HTMLInputElement).value).toBe("new@example.org");
    expect(apiPost).not.toHaveBeenCalled();
  });

  it("keeps a saved personal address visible when email delivery is not configured", async () => {
    recoveryEnabled = false;
    mount();
    fireEvent.click(await screen.findByRole("button", { name: "Manage alice@example.com" }));
    const dialog = await screen.findByRole("dialog", { name: "Manage user" });
    const input = await within(dialog).findByLabelText("Personal email") as HTMLInputElement;
    expect(input.value).toBe("personal@elsewhere.org");
    expect(input.readOnly).toBe(false);
    expect(within(dialog).queryByRole("button", { name: "Send password link" })).toBeNull();
    fireEvent.submit(input.closest("form")!);
    expect(apiPost).not.toHaveBeenCalled();
  });

  it("explains when no personal address is saved on this installation", async () => {
    const get = vi.mocked(apiGet).getMockImplementation()!;
    vi.mocked(apiGet).mockImplementation(async (...args) => ({ ...await get(...args) as object, recovery_email: null }));
    mount();
    fireEvent.click(await screen.findByRole("button", { name: "Manage alice@example.com" }));
    expect(await screen.findByText("No personal address is saved on this installation.")).toBeTruthy();
  });

  it("lets an admin opt into forwarding to the personal address when creating a user", async () => {
    mount();
    await screen.findByText("2 users");
    fireEvent.click(screen.getByRole("button", { name: "Add user" }));
    const dialog = await screen.findByRole("dialog", { name: "Add user" });
    const option = within(dialog).getByRole("checkbox", { name: /Forward incoming mail/ });
    expect((option as HTMLInputElement).checked).toBe(false);
    fireEvent.change(within(dialog).getByLabelText("Mailbox address"), { target: { value: "new" } });
    fireEvent.change(within(dialog).getByLabelText("Personal email"), { target: { value: "personal@example.org" } });
    fireEvent.click(option);
    fireEvent.click(within(dialog).getByRole("button", { name: "Create user and send invitation" }));
    await waitFor(() => expect(apiPost).toHaveBeenCalledExactlyOnceWith("/integrations/franklymail/mailboxes", {
      email: "new@example.com", personal_email: "personal@example.org", forward_to_personal: true, send_invitation: true, language: "en",
    }));
  });
  it.each([false, true])("creates without email and reports forwarding failure=%s accurately", async (failedForwarding) => {
    vi.mocked(apiPost).mockResolvedValue({ ok: true, invitation_sent: false, forwarding_configured: !failedForwarding });
    mount();
    await screen.findByText("2 users");
    fireEvent.click(screen.getByRole("button", { name: "Add user" }));
    const dialog = await screen.findByRole("dialog", { name: "Add user" });
    fireEvent.change(within(dialog).getByLabelText("Mailbox address"), { target: { value: "new" } });
    fireEvent.change(within(dialog).getByLabelText("Personal email"), { target: { value: "personal@example.org" } });
    fireEvent.click(within(dialog).getByRole("checkbox", { name: /Forward incoming mail/ }));
    fireEvent.click(within(dialog).getByRole("checkbox", { name: /Send invitation now/ }));
    fireEvent.click(within(dialog).getByRole("button", { name: "Create user" }));
    await waitFor(() => expect(apiPost).toHaveBeenCalledExactlyOnceWith("/integrations/franklymail/mailboxes", {
      email: "new@example.com", personal_email: "personal@example.org", forward_to_personal: true, send_invitation: false, language: "en",
    }));
    await waitFor(() => failedForwarding
      ? expect(toast.warning).toHaveBeenCalledWith("Mailbox created without sending email, but forwarding could not be confirmed. Open Manage user to check it.", { duration: 12_000 })
      : expect(toast.success).toHaveBeenCalledWith("Mailbox created without sending email"));
    if (failedForwarding) {
      const result = await screen.findByRole("dialog", { name: "Mailbox created" });
      expect(within(result).getByRole("alert").textContent).toContain("forwarding could not be confirmed");
      expect(within(result).getByText("No welcome invitation was sent.")).toBeTruthy();
      expect(within(result).queryByRole("button", { name: "Create user" })).toBeNull();
      fireEvent.click(within(result).getAllByRole("button", { name: "Close" }).at(-1)!);
      expect(screen.queryByRole("dialog")).toBeNull();
    } else {
      await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    }
  });

  it.each([false, true])("sends a saved user's invitation later and handles failure=%s", async (failure) => {
    const get = vi.mocked(apiGet).getMockImplementation()!;
    vi.mocked(apiGet).mockImplementation(async (...args) => ({ ...await get(...args) as object, onboarding_pending: true }));
    if (failure) vi.mocked(apiPost).mockRejectedValue(new Error("Email delivery failed"));
    mount();
    fireEvent.click(await screen.findByRole("button", { name: "Manage alice@example.com" }));
    fireEvent.click(await screen.findByRole("button", { name: "Send invitation" }));
    await waitFor(() => expect(apiPost).toHaveBeenCalledExactlyOnceWith("/integrations/franklymail/invitations", { email: "alice@example.com", language: "en" }));
    expect(await screen.findByText(failure ? "Email delivery failed" : "Invitation sent. It expires in 24 hours.")).toBeTruthy();
  });

  it("searches users and opens mailbox controls in a dialog", async () => {
    mount();
    await screen.findByRole("button", { name: "Manage alice@example.com" });
    fireEvent.change(screen.getByRole("textbox", { name: "Search users" }), { target: { value: "alice" } });
    expect(screen.queryByRole("button", { name: "Manage bob@example.com" })).toBeNull();
    fireEvent.click(screen.getByRole("button", { name: "Manage alice@example.com" }));
    const dialog = await screen.findByRole("dialog", { name: "Manage user" });
    expect((await within(dialog).findByLabelText("Personal email") as HTMLInputElement).value).toBe("personal@elsewhere.org");
    expect(within(dialog).getByText("Automatic forwarding")).toBeTruthy();
    fireEvent.click(within(dialog).getByRole("button", { name: "Close" }));
    expect(screen.queryByRole("dialog")).toBeNull();
  });

  it.each([false, true])("handles creation with failure=%s without losing entered details", async (failure) => {
    if (failure) vi.mocked(apiPost).mockRejectedValue(new Error("This mailbox already exists"));
    mount();
    await screen.findByText("2 users");
    fireEvent.click(screen.getByRole("button", { name: "Add user" }));
    const dialog = await screen.findByRole("dialog", { name: "Add user" });
    fireEvent.change(within(dialog).getByLabelText("Mailbox address"), { target: { value: "new" } });
    fireEvent.change(within(dialog).getByLabelText("Personal email"), { target: { value: "personal@elsewhere.org" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Create user and send invitation" }));
    await waitFor(() => expect(apiPost).toHaveBeenCalledExactlyOnceWith("/integrations/franklymail/mailboxes", { email: "new@example.com", personal_email: "personal@elsewhere.org", language: "en", send_invitation: true, forward_to_personal: false }));
    if (failure) {
      expect((await within(dialog).findByRole("alert")).textContent).toContain("already exists");
      expect((within(dialog).getByLabelText("Mailbox address") as HTMLInputElement).value).toBe("new");
    } else {
      await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    }
  });


  it("shows the server domain and prevents existing names even when the user list is filtered", async () => {
    mount();
    await screen.findByText("2 users");
    fireEvent.change(screen.getByRole("textbox", { name: "Search users" }), { target: { value: "bob" } });
    fireEvent.click(screen.getByRole("button", { name: "Add user" }));
    const dialog = await screen.findByRole("dialog", { name: "Add user" });
    expect(within(dialog).getByText("@example.com")).toBeTruthy();
    const name = within(dialog).getByLabelText("Mailbox address");
    const submit = within(dialog).getByRole("button", { name: "Create user and send invitation" }) as HTMLButtonElement;
    fireEvent.change(within(dialog).getByLabelText("Personal email"), { target: { value: "personal@elsewhere.org" } });
    expect(submit.disabled).toBe(true);
    fireEvent.change(name, { target: { value: " ALICE " } });
    expect((await within(dialog).findByRole("alert")).textContent).toContain("already taken");
    expect(name.getAttribute("aria-invalid")).toBe("true");
    expect(submit.disabled).toBe(true);
    fireEvent.submit(submit.closest("form")!);
    expect(apiPost).not.toHaveBeenCalled();
    fireEvent.change(name, { target: { value: "new.name" } });
    expect(within(dialog).queryByRole("alert")).toBeNull();
    expect(submit.disabled).toBe(false);
  });

  it.each(["name@other.org", "first last", ".name", "name..last"])("rejects invalid local names: %s", async (value) => {
    mount();
    await screen.findByText("2 users");
    fireEvent.click(screen.getByRole("button", { name: "Add user" }));
    const dialog = await screen.findByRole("dialog", { name: "Add user" });
    fireEvent.change(within(dialog).getByLabelText("Mailbox address"), { target: { value } });
    expect((await within(dialog).findByRole("alert")).textContent).toContain("valid mailbox name");
    const submit = within(dialog).getByRole("button", { name: "Create user and send invitation" }) as HTMLButtonElement;
    expect(submit.disabled).toBe(true);
    fireEvent.submit(submit.closest("form")!);
    expect(apiPost).not.toHaveBeenCalled();
  });

  it("uses the configured dev domain instead of a hardcoded production domain", async () => {
    vi.mocked(apiGet).mockResolvedValue({ mailboxes: [], domains: ["tnq.test"], recovery_enabled: true });
    mount();
    await screen.findByText("No users yet.");
    fireEvent.click(screen.getByRole("button", { name: "Add user" }));
    const dialog = await screen.findByRole("dialog", { name: "Add user" });
    expect(within(dialog).getByText("@tnq.test")).toBeTruthy();
    expect(within(dialog).queryByRole("combobox")).toBeNull();
    fireEvent.change(within(dialog).getByLabelText("Mailbox address"), { target: { value: "New.Name" } });
    fireEvent.change(within(dialog).getByLabelText("Personal email"), { target: { value: "personal@elsewhere.org" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Create user and send invitation" }));
    await waitFor(() => expect(apiPost).toHaveBeenCalledExactlyOnceWith("/integrations/franklymail/mailboxes", { email: "new.name@tnq.test", personal_email: "personal@elsewhere.org", language: "en", send_invitation: true, forward_to_personal: false }));
  });

  it("allows preparation before email delivery is configured", async () => {
    recoveryEnabled = false;
    mount();
    await screen.findByText(/Welcome emails are not configured yet/);
    expect((screen.getByRole("button", { name: "Add user" }) as HTMLButtonElement).disabled).toBe(false);
    fireEvent.click(screen.getByRole("button", { name: "Add user" }));
    const dialog = await screen.findByRole("dialog", { name: "Add user" });
    const invitation = within(dialog).getByRole("checkbox", { name: /Send invitation now/ }) as HTMLInputElement;
    expect(invitation.disabled).toBe(true);
    expect(invitation.checked).toBe(false);
    fireEvent.change(within(dialog).getByLabelText("Mailbox address"), { target: { value: "new" } });
    fireEvent.change(within(dialog).getByLabelText("Personal email"), { target: { value: "personal@example.org" } });
    fireEvent.click(within(dialog).getByRole("button", { name: "Create user" }));
    await waitFor(() => expect(apiPost).toHaveBeenCalledWith("/integrations/franklymail/mailboxes", expect.objectContaining({ send_invitation: false })));
    expect(screen.getByRole("button", { name: "Manage bob@example.com" })).toBeTruthy();
  });


  it.each([false, true])("requires explicit address confirmation for deletion and handles failure=%s", async (failure) => {
    if (failure) vi.mocked(apiPost).mockRejectedValue(new Error("Provider could not confirm deletion"));
    mount();
    fireEvent.click(await screen.findByRole("button", { name: "Manage alice@example.com" }));
    fireEvent.click(await screen.findByRole("button", { name: "Delete user" }));
    const dialog = await screen.findByRole("dialog", { name: "Delete user" });
    const submit = within(dialog).getByRole("button", { name: "Delete user" }) as HTMLButtonElement;
    expect(submit.disabled).toBe(true);
    expect(apiPost).not.toHaveBeenCalled();
    const confirmation = within(dialog).getByLabelText("Type alice@example.com to confirm");
    fireEvent.change(confirmation, { target: { value: "bob@example.com" } });
    fireEvent.submit(submit.closest("form")!);
    expect(apiPost).not.toHaveBeenCalled();
    fireEvent.change(confirmation, { target: { value: "alice@example.com" } });
    fireEvent.click(submit);
    await waitFor(() => expect(apiPost).toHaveBeenCalledExactlyOnceWith("/integrations/franklymail/mailboxes/delete", { email: "alice@example.com", mailbox_id: "1", confirmation: "alice@example.com" }, { accountId: "admin" }));
    if (failure) {
      expect((await within(dialog).findByRole("alert")).textContent).toContain("Provider could not confirm deletion");
      expect((confirmation as HTMLInputElement).value).toBe("alice@example.com");
    } else {
      await waitFor(() => expect(screen.queryByRole("dialog")).toBeNull());
    }
  });

  it("cancels deletion without sending a request and prevents deleting the active account", async () => {
    useAuthStore.setState({ accounts: [{ id: "admin", email: "alice@example.com", imapHost: "imap.example.com", smtpHost: "smtp.example.com", isAdmin: true }] });
    mount();
    fireEvent.click(await screen.findByRole("button", { name: "Manage alice@example.com" }));
    expect((await screen.findByRole("button", { name: "Delete user" }) as HTMLButtonElement).disabled).toBe(true);
    fireEvent.click(screen.getByRole("button", { name: "Close" }));
    fireEvent.click(screen.getByRole("button", { name: "Manage bob@example.com" }));
    fireEvent.click(await screen.findByRole("button", { name: "Delete user" }));
    fireEvent.click(screen.getByRole("button", { name: "Cancel" }));
    expect(screen.getByRole("dialog", { name: "Manage user" })).toBeTruthy();
    expect(apiPost).not.toHaveBeenCalled();
  });

  it("keeps another administrator's mailbox read-only", async () => {
    vi.mocked(apiGet).mockImplementation(async (path) => path.includes("/settings?") ? {
      forwarding: { enabled: false, address: "", keep_copy: true }, revision: "revision", existing_rules: false, externally_managed: false, recovery_email: "boss@elsewhere.org", protected: true,
    } : { mailboxes: [{ id: "3", address: "boss@example.com", protected: true }], domains: ["example.com"], recovery_enabled: true });
    mount();
    fireEvent.click(await screen.findByRole("button", { name: "Manage boss@example.com" }));
    const dialog = await screen.findByRole("dialog", { name: "Manage user" });
    expect(await within(dialog).findByText(/Only its owner can change its recovery address or forwarding/)).toBeTruthy();
    expect((within(dialog).getByLabelText("Personal email") as HTMLInputElement).disabled).toBe(true);
    expect((within(dialog).getByRole("button", { name: "Send password link" }) as HTMLButtonElement).disabled).toBe(true);
    expect((within(dialog).getByRole("checkbox", { name: "Enable forwarding" }).closest("fieldset") as HTMLFieldSetElement).disabled).toBe(true);
    expect((within(dialog).getByRole("button", { name: "Delete user" }) as HTMLButtonElement).disabled).toBe(true);
    expect(apiPost).not.toHaveBeenCalled();
  });

  it("labels the users page and creation action in French", async () => {
    useLanguageStore.setState({ language: "fr" });
    mount();
    expect(await screen.findByRole("heading", { name: "Utilisateurs" })).toBeTruthy();
    await screen.findByText("2 utilisateurs");
    expect(screen.getByRole("button", { name: "Ajouter un utilisateur" })).toBeTruthy();
    fireEvent.click(screen.getByRole("button", { name: "Ajouter un utilisateur" }));
    const dialog = await screen.findByRole("dialog", { name: "Ajouter un utilisateur" });
    fireEvent.change(within(dialog).getByLabelText("Adresse de la boîte mail"), { target: { value: "new" } });
    fireEvent.change(within(dialog).getByLabelText("Adresse e-mail personnelle"), { target: { value: "personal@example.org" } });
    fireEvent.submit(within(dialog).getByLabelText("Adresse e-mail personnelle").closest("form")!);
    await waitFor(() => expect(apiPost).toHaveBeenCalledExactlyOnceWith("/integrations/franklymail/mailboxes", {
      email: "new@example.com", personal_email: "personal@example.org", language: "fr", send_invitation: true, forward_to_personal: false,
    }));
  });
});
