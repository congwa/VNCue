import tailwindcss from "@tailwindcss/vite";
import react from "@vitejs/plugin-react";
import { defineConfig } from "vite";

export default defineConfig({
  // 相对路径：可部署在任意子目录。
  base: "./",
  plugins: [react(), tailwindcss()],
  server: { port: 1430, strictPort: true, host: "127.0.0.1" },
  build: { chunkSizeWarningLimit: 800 },
});
