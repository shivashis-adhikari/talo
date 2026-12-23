import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [
    react(),
    // Every web view TALO runs in reads WOFF2, so the older copies would only add to the download.
    { name: "woff2-only", enforce: "pre", transform: (code, id) => (id.includes("@fontsource") ? code.replace(/, url\([^)]+\.woff\) format\('woff'\)/g, "") : null) },
  ],
  clearScreen: false,
  build: { target: "safari16.4", assetsInlineLimit: 0, chunkSizeWarningLimit: 900 },
  // Only used in a browser while working on the interface. See crates/library/examples/bridge.rs.
  server: { strictPort: true, proxy: { "/bridge": `http://127.0.0.1:${process.env.BRIDGE_PORT ?? 7340}` } },
});
