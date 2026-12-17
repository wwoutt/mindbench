import { defineConfig } from "vite";
import vue from "@vitejs/plugin-vue";

// Tauri expects a fixed dev port.
export default defineConfig({
  plugins: [vue()],
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    watch: { ignored: ["**/src-tauri/**"] },
    // The dev UI in a browser: MCP tool pages from the dev bridge (bridge.ts mcpAppUrl).
    proxy: { "/mcpapp/": "http://127.0.0.1:1421" },
  },
  build: { target: "es2022" },
});
