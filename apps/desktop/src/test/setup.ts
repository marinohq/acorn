import "@testing-library/jest-dom/vitest";
import { configure } from "@testing-library/react";

// The default is one second. A loaded machine or CI runner needs longer to draw a page.
// A test that finds what it waits for still finishes at once.
configure({ asyncUtilTimeout: 10_000 });

// jsdom has no `arrayBuffer` on files. Every web view has it.
Blob.prototype.arrayBuffer ??= function (this: Blob) {
  return new Promise((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () => resolve(reader.result as ArrayBuffer);
    reader.onerror = () => reject(reader.error);
    reader.readAsArrayBuffer(this);
  });
};
