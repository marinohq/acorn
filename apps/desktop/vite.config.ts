import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  build: {
    // Loaded from disk inside the app, not over a network; xterm + WebGL is most of it.
    chunkSizeWarningLimit: 1200,
  },
  server: {
    port: 1420,
    strictPort: true,
    host: "127.0.0.1",
    // The community looks are bundled from the repository root. A test reads the crates.
    fs: { allow: [".", "../../community", "../../crates"] },
  },
  test: {
    environment: "jsdom",
    globals: true,
    setupFiles: ["./src/test/setup.ts"],
    // Style sheets stay empty, but for the tests that read them.
    css: { include: [/(app|symbols)\.css\?raw$/] },
    testTimeout: 120_000,
  },
});
