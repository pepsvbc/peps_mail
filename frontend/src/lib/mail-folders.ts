import { translate as t } from "@/lib/i18n";
import type { Folder } from "@/types/folder";

/** Return the server's raw mailbox name, never a translated display label. */
export function findTrashFolder(folders: Folder[]): string | undefined {
  const selectable = folders.filter(folder => !folder.attributes?.some(attr => attr.toLowerCase() === "\\noselect"));
  const special = selectable.find(folder => folder.attributes?.some(attr => attr.toLowerCase() === "\\trash"));
  if (special) return special.name;
  const names = ["trash", "deleted items", "deleted messages", "bin", "corbeille", "éléments supprimés"];
  const root = selectable.find(folder => names.includes(folder.name.toLowerCase()));
  if (root) return root.name;
  return selectable.find(folder => {
    const leaf = folder.delimiter ? folder.name.split(folder.delimiter).at(-1) : folder.name;
    return names.includes(leaf?.toLowerCase() ?? "");
  })?.name;
}

export function findJunkFolder(folders: Folder[]): string | undefined {
  const special = folders.find(folder => folder.attributes?.some(attr => attr.toLowerCase() === "\\junk"));
  if (special) return special.name;
  return folders.find(folder => {
    const leaf = folder.delimiter ? folder.name.split(folder.delimiter).at(-1) : folder.name;
    return ["spam", "junk", "junk mail", "junk email", "junk e-mail"].includes(leaf?.toLowerCase() ?? "");
  })?.name;
}

/** Map raw folder names to user-friendly display names. */
export function formatFolderName(name: string): string {
  const lower = name.toLowerCase();
  if (lower === "inbox") return t("Inbox");
  if (lower === "drafts" || lower === "[gmail]/drafts") return t("Drafts");
  if (["sent", "sent items", "sent mail", "[gmail]/sent mail"].includes(lower)) return t("Sent");
  if (["trash", "deleted items", "deleted messages", "[gmail]/trash"].includes(lower)) return t("Trash");
  if (["junk", "junk mail", "junk email", "junk e-mail", "spam", "[gmail]/spam"].includes(lower)) return t("Spam");
  if (lower === "archive" || lower === "[gmail]/all mail") return t("Archive");
  if (lower === "starred" || lower === "flagged") return t("Starred");
  return name;
}
