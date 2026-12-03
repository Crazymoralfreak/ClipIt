import react from "@vitejs/plugin-react";
import { defineConfig } from "vitest/config";

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**", "**/crates/**", "**/target/**"] },
  },
  // Two pages: the main window, and the overlay with only what it shows.
  build: {
    rolldownOptions: { input: { main: "index.html", overlay: "overlay.html" } },
  },
  // Only logic without a window is tested here: no page is opened. The rules
  // of the release scripts are tested the same way.
  test: {
    environment: "node",
    include: ["src/**/*.test.ts", "scripts/**/*.test.mjs"],
  },
});
