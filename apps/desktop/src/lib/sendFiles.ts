/** Files the user pasted or dropped into a terminal, on their way to its server. */

/** As much as the backend takes (`MAX_PUT_BYTES`). */
const MAX_BYTES = 32 * 1024 * 1024;
const MAX_FILES = 20;

const ENDINGS: Record<string, string> = {
  "image/png": "png",
  "image/jpeg": "jpg",
  "image/gif": "gif",
  "image/webp": "webp",
};

/** `pasted-20261231-142501.png`: a picture from the clipboard has no name of its own. */
export function pictureName(type: string, now = new Date()): string | null {
  const ending = ENDINGS[type];
  if (!ending) return null;
  const two = (n: number) => String(n).padStart(2, "0");
  const day = `${now.getFullYear()}${two(now.getMonth() + 1)}${two(now.getDate())}`;
  return `pasted-${day}-${two(now.getHours())}${two(now.getMinutes())}${two(now.getSeconds())}.${ending}`;
}

export type PutFile = (folder: string, name: string, bytes: Uint8Array) => Promise<string>;

/** Where copied pictures go. The system there clears it by itself. */
const FOR_PICTURES = "/tmp";

/** Send a picture from the clipboard. Returns its path on the server, for the shell. */
export async function sendPicture(file: File, put: PutFile): Promise<string> {
  const name = pictureName(file.type);
  if (!name) throw new Error("This kind of picture can't be pasted.");
  if (file.size > MAX_BYTES) throw new Error("That picture is too large to paste.");
  const bytes = new Uint8Array(await file.arrayBuffer());
  // Windows servers have no /tmp. The home folder is always there.
  return put(FOR_PICTURES, name, bytes).catch(() => put(".", name, bytes));
}

/** Send files into a folder of the server. Returns their paths there, for the shell. */
export async function sendFiles(
  files: readonly File[],
  folder: string,
  put: PutFile,
): Promise<string> {
  if (files.length > MAX_FILES) throw new Error("Copy that many files on the Files page.");
  const large = files.find((f) => f.size > MAX_BYTES);
  if (large) throw new Error(`${large.name} is too large to drop here. Copy it on the Files page.`);
  const words: string[] = [];
  for (const f of files) {
    const bytes = await f.arrayBuffer().catch(() => {
      throw new Error(`${f.name} can't be read. Folders are copied on the Files page.`);
    });
    words.push(await put(folder, f.name, new Uint8Array(bytes)));
  }
  return words.join(" ");
}
