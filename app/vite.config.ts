import { defineConfig } from "vitest/config";
import react from "@vitejs/plugin-react";

process.env.TZ = "Asia/Seoul";

export default defineConfig({
  plugins: [react()],
  clearScreen: false,
  server: { port: 1420, strictPort: true },
  build: { outDir: "dist", target: "safari15" },
  test: { environment: "node", include: ["src/**/*.test.ts"] },
});
