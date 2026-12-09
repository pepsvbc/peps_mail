import { fireEvent, render, screen, waitFor } from "@testing-library/react";
import { beforeEach, expect, it, vi } from "vitest";
import { toast } from "sonner";
import { useUiStore } from "@/stores/useUiStore";
import { useLanguageStore } from "@/lib/i18n";
import { MessageActionBar } from "../MessageActionBar";
import { BulkActionBar } from "../BulkActionBar";

const { move, remove, folders } = vi.hoisted(() => ({
  move: { mutate: vi.fn(), mutateAsync: vi.fn() },
  remove: { mutate: vi.fn(), mutateAsync: vi.fn() },
  folders: { data: { folders: [{ name: "Deleted Items", attributes: ["\\Trash"] }] } },
}));
vi.mock("sonner", () => ({ toast: { error: vi.fn() } }));
vi.mock("@/hooks/useMessages", () => ({
  useMessage: () => ({ data: { uid: 7, flags: [] } }),
  useUpdateFlags: () => ({ mutate: vi.fn(), mutateAsync: vi.fn() }),
  useMoveMessage: () => move,
  useDeleteMessage: () => remove,
}));
vi.mock("@/hooks/useFolders", () => ({ useFolders: () => folders }));
vi.mock("@/hooks/useTags", () => ({ useTags: () => ({ data: { tags: [] } }), useBulkAddTag: () => ({ mutate: vi.fn() }) }));
vi.mock("../TagPicker", () => ({ TagPicker: () => null }));
vi.mock("../MoveToFolderMenu", () => ({ MoveToFolderMenu: () => null }));

beforeEach(() => {
  vi.clearAllMocks();
  move.mutateAsync.mockResolvedValue({}); remove.mutateAsync.mockResolvedValue({});
  useLanguageStore.setState({ language: "fr" });
  useUiStore.setState({ activeFolder: "INBOX", selectedMessageUid: 7, selectedMessageUids: [7, 8], effectiveAnimationMode: "off" });
  folders.data.folders = [{ name: "Deleted Items", attributes: ["\\Trash"] }];
});

it("the French delete button moves into Deleted Items using the server name", () => {
  render(<MessageActionBar />);
  fireEvent.click(screen.getByRole("button", { name: "Supprimer" }));
  expect(move.mutate).toHaveBeenCalledWith({ fromFolder: "INBOX", toFolder: "Deleted Items", uid: 7 }, expect.any(Object));
  expect(remove.mutate).not.toHaveBeenCalled();
});
it("permanently deletes from the resolved trash folder", () => {
  useUiStore.setState({ activeFolder: "Deleted Items" });
  render(<MessageActionBar />);
  fireEvent.click(screen.getByRole("button", { name: "Supprimer" }));
  expect(remove.mutate).toHaveBeenCalledWith({ folder: "Deleted Items", uid: 7 }, expect.any(Object));
  expect(move.mutate).not.toHaveBeenCalled();
});
it("bulk deletion moves every selected message into the real trash", async () => {
  render(<BulkActionBar />);
  fireEvent.click(screen.getByTitle("Supprimer"));
  await waitFor(() => expect(move.mutateAsync).toHaveBeenCalledTimes(2));
  expect(move.mutateAsync).toHaveBeenCalledWith({ fromFolder: "INBOX", toFolder: "Deleted Items", uid: 7 });
  expect(move.mutateAsync).toHaveBeenCalledWith({ fromFolder: "INBOX", toFolder: "Deleted Items", uid: 8 });
  expect(remove.mutateAsync).not.toHaveBeenCalled();
});
it("bulk deletion is permanent only inside the real trash", async () => {
  useUiStore.setState({ activeFolder: "Deleted Items" });
  render(<BulkActionBar />);
  fireEvent.click(screen.getByTitle("Supprimer"));
  await waitFor(() => expect(remove.mutateAsync).toHaveBeenCalledTimes(2));
  expect(remove.mutateAsync).toHaveBeenCalledWith({ folder: "Deleted Items", uid: 7 });
  expect(move.mutateAsync).not.toHaveBeenCalled();
});
it.each([MessageActionBar, BulkActionBar])("shows an error without deleting anything if no trash can be resolved", Component => {
  folders.data.folders = [];
  render(<Component />);
  fireEvent.click(screen.getByTitle("Supprimer"));
  expect(toast.error).toHaveBeenCalledWith("Aucun dossier Corbeille trouvé. Choisissez une destination avec Déplacer vers un dossier.");
  expect(move.mutate).not.toHaveBeenCalled(); expect(move.mutateAsync).not.toHaveBeenCalled();
  expect(remove.mutate).not.toHaveBeenCalled(); expect(remove.mutateAsync).not.toHaveBeenCalled();
});
