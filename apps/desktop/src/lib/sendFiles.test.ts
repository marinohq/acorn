import { expect, it, vi } from "vitest";
import { pictureName, sendFiles, sendPicture } from "./sendFiles";

const file = (name: string, text = "x", type = "") => new File([text], name, { type });

it("names a picture by its time, and only pictures", () => {
  const at = new Date(2026, 11, 31, 4, 5, 6);
  expect(pictureName("image/png", at)).toBe("pasted-20261231-040506.png");
  expect(pictureName("image/svg+xml", at)).toBeNull();
  expect(pictureName("text/html", at)).toBeNull();
});

it("puts a picture where there is no /tmp into the home folder", async () => {
  const put = vi.fn(async (folder: string, name: string) => {
    if (folder === "/tmp") throw new Error("no such folder");
    return `${folder}/${name}`;
  });
  expect(await sendPicture(file("image.png", "x", "image/png"), put)).toMatch(/^\.\/pasted-.*png$/);
});

it("sends files one after the other and gives their paths", async () => {
  const put = vi.fn(async (folder: string, name: string) => `${folder}/${name}`);
  expect(await sendFiles([file("a"), file("b")], "/srv", put)).toBe("/srv/a /srv/b");
  await expect(sendFiles(Array(21).fill(file("a")), "/srv", put)).rejects.toThrow("Files page");
  const large = file("big");
  Object.defineProperty(large, "size", { value: 40 * 1024 * 1024 });
  await expect(sendFiles([file("a"), large], "/srv", put)).rejects.toThrow("big is too large");
  // Nothing was sent of a drop that can't be sent whole.
  expect(put).toHaveBeenCalledTimes(2);
});
