import "@testing-library/jest-dom/vitest";
import { configure } from "@testing-library/react";

// Only there to end a test that hangs. A page is compiled when it is first opened, and that took
// over ten seconds on a busy computer. Whoever finds what it waits for goes on at once.
configure({ asyncUtilTimeout: 30_000 });

// jsdom has no `arrayBuffer` on files. Every web view has it.
Blob.prototype.arrayBuffer ??= function (this: Blob) {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(reader.result as ArrayBuffer);
    reader.onerror = () => reject(reader.error);
    reader.readAsArrayBuffer(this);
  });
};
