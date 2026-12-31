import "@testing-library/jest-dom/vitest";
import { configure } from "@testing-library/react";

// The default is one second. A loaded machine or CI runner needs longer to draw a page.
// A test that finds what it waits for still finishes at once.
configure({ asyncUtilTimeout: 10_000 });
