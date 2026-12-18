import path from "node:path";
import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

export default defineConfig({
  plugins: [
    // Tailwind CSS v4 Vite plugin - must be before React plugin
    tailwindcss(),
    react(),
  ],
  resolve: {
    alias: {
      "@": path.resolve(import.meta.dirname, "./src"),
    },
  },
  build: {
    outDir: "dist",
  },
  server: {
    watch: {
      ignored: [
        "**/src-tauri/**",
        "**/docs/**",
        "**/.claude/**",
        "**/.githooks/**",
        "**/.github/**",
        "**/scripts/**",
      ],
    },
  },
});
