import { defineConfig } from "vite";

export default defineConfig({
  // Запрещаем Vite очищать терминал, чтобы видеть логи Tauri
  clearScreen: false,
  server: {
    port: 5173,
    strictPort: true,
  }
});