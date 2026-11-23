import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import path from "path";

// @ts-expect-error process is a nodejs global
const host = process.env.TAURI_DEV_HOST;

export default defineConfig({
  plugins: [react()],
  resolve: {
    alias: {
      "@": path.resolve(__dirname, "./src"),
      "@shared": path.resolve(__dirname, "./src/shared"),
      "@renderer": path.resolve(__dirname, "./src/alpha"),
    },
  },
  define: {
    'process.env.PIA_BASE_URL': JSON.stringify('https://api-engine.wign.dev'),
    'process.env.PIA_WS_URL': JSON.stringify('wss://api-engine.wign.dev/api/v1/ws'),
    'import.meta.env.VITE_PIA_BASE_URL': JSON.stringify('https://api-engine.wign.dev'),
    'import.meta.env.VITE_PIA_WS_URL': JSON.stringify('wss://api-engine.wign.dev/api/v1/ws'),
  },
  optimizeDeps: {
    exclude: ['maplibre-gl'],
  },
  clearScreen: false,
  server: {
    port: 1420,
    strictPort: true,
    host: host || false,
    hmr: host
      ? {
          protocol: "ws",
          host,
          port: 1421,
        }
      : undefined,
    watch: {
      ignored: ["**/src-tauri/**", "**/target/**", "**/target*/**", "**/*.pdb", "**/*.exe"],
    },
  },
});
