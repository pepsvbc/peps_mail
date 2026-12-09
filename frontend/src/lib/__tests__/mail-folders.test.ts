import { afterEach, expect, it } from "vitest";
import { findTrashFolder, formatFolderName } from "../mail-folders";
import { useLanguageStore } from "@/lib/i18n";
import type { Folder } from "@/types/folder";

const folder = (name: string, attributes: string[] = [], delimiter: string | null = "/"): Folder =>
  ({ name, attributes, delimiter, is_subscribed: true, total_count: 0, unread_count: 0 });
afterEach(() => useLanguageStore.setState({ language: "en" }));

it("prefers the IMAP special-use attribute over a folder merely named Trash", () => {
  expect(findTrashFolder([folder("Trash"), folder("Messages effacés", ["\\Trash"])] )).toBe("Messages effacés");
});
it.each([
  ["Deleted Items", "/"], ["Deleted Messages", "/"], ["Trash", "/"],
  ["[Gmail]/Trash", "/"], ["INBOX.Trash", "."], ["Corbeille", null],
])("recognizes %s without changing its raw name", (name, delimiter) => {
  expect(findTrashFolder([folder("INBOX"), folder(name!, [], delimiter)] )).toBe(name);
});
it("keeps French display labels separate from IMAP folder names", () => {
  useLanguageStore.setState({ language: "fr" });
  expect(formatFolderName("Deleted Items")).toBe("Corbeille");
  expect(findTrashFolder([folder("Deleted Items")])).toBe("Deleted Items");
});
it("excludes nonselectable folders and never invents a destination", () => {
  expect(findTrashFolder([folder("Deleted Items", ["\\NoSelect", "\\Trash"]), folder("INBOX")])).toBeUndefined();
  expect(findTrashFolder([])).toBeUndefined();
  expect(findTrashFolder([folder("Trash collection")])).toBeUndefined();
});
it("prefers the root trash over a similarly named nested folder", () => {
  expect(findTrashFolder([folder("Projects/Trash"), folder("Deleted Items")])).toBe("Deleted Items");
});
