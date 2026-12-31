/**
 * Images the user brings: host icons and the app image. They are stored inline as data: URLs and
 * only ever shown through <img>, where an SVG can't run scripts or load anything.
 */

export interface CustomIcon {
  id: string;
  name: string;
  url: string;
}

const MAX_SVG_BYTES = 200 * 1024;
const MAX_FILE_BYTES = 10 * 1024 * 1024;
const MAX_ICONS = 100;
const URL_RE = /^data:image\/(?:png|svg\+xml);base64,[A-Za-z0-9+/]+=*$/;
/** What the file picker offers. */
export const IMAGE_TYPES = "image/svg+xml,image/png,image/jpeg,image/webp";

export function isImageUrl(v: unknown): v is string {
  return typeof v === "string" && v.length < 1_000_000 && URL_RE.test(v);
}

/** Keep only well-formed icons from storage. */
export function iconsFrom(v: unknown): CustomIcon[] {
  if (!Array.isArray(v)) return [];
  return v
    .filter(
      (x): x is CustomIcon =>
        typeof x?.id === "string" && typeof x.name === "string" && isImageUrl(x.url),
    )
    .slice(0, MAX_ICONS)
    .map(({ id, name, url }) => ({ id, name: name.slice(0, 60), url }));
}

function readAs(file: File, how: "readAsText" | "readAsDataURL"): Promise<string> {
  return new Promise((resolve, reject) => {
    const r = new FileReader();
    r.onload = () => resolve(String(r.result));
    r.onerror = () => reject(new Error(`Couldn't read ${file.name}.`));
    r[how](file);
  });
}

/** SVGs are kept as they are. Photos and PNG images are scaled down to `size`, so they stay small. */
export async function readImage(file: File, size = 128): Promise<string> {
  if (!IMAGE_TYPES.split(",").includes(file.type)) {
    throw new Error("Choose an SVG or PNG file.");
  }
  if (file.type === "image/svg+xml") {
    if (file.size > MAX_SVG_BYTES) throw new Error("That SVG is larger than 200 KB.");
    const text = await readAs(file, "readAsText");
    const root = new DOMParser().parseFromString(text, "image/svg+xml").documentElement;
    if (root.localName !== "svg" || root.getElementsByTagName("parsererror").length > 0) {
      throw new Error(`${file.name} isn't an SVG image.`);
    }
    const bytes = new TextEncoder().encode(text);
    return `data:image/svg+xml;base64,${btoa(Array.from(bytes, (b) => String.fromCharCode(b)).join(""))}`;
  }
  if (file.size > MAX_FILE_BYTES) throw new Error("That image is larger than 10 MB.");
  const img = new Image();
  img.src = await readAs(file, "readAsDataURL");
  try {
    await img.decode();
  } catch {
    throw new Error(`${file.name} isn't an image this app can open.`);
  }
  const scale = Math.min(1, size / Math.max(img.naturalWidth, img.naturalHeight));
  const canvas = document.createElement("canvas");
  canvas.width = Math.max(1, Math.round(img.naturalWidth * scale));
  canvas.height = Math.max(1, Math.round(img.naturalHeight * scale));
  const ctx = canvas.getContext("2d");
  if (!ctx) throw new Error(`Couldn't read ${file.name}.`);
  ctx.imageSmoothingQuality = "high";
  ctx.drawImage(img, 0, 0, canvas.width, canvas.height);
  return canvas.toDataURL("image/png");
}

export async function readIcon(file: File): Promise<CustomIcon> {
  const name = file.name.replace(/\.[a-z0-9]+$/i, "").slice(0, 60) || "Icon";
  return { id: crypto.randomUUID(), name, url: await readImage(file) };
}
