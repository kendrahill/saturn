import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

export default defineConfig({
  plugins: [react(), tailwindcss()],
  build: {
    target: "es2022",
    rollupOptions: {
      output: {
        manualChunks(id) {
          if (id.includes("FoundationAdmin")) {
            return "saturn-admin-restricted";
          }
          if (id.includes("@stellar/stellar-sdk")) {
            return "stellar-sdk";
          }
        },
      },
    },
  },
});
