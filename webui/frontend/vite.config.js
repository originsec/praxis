import { defineConfig } from "vite";
import react from "@vitejs/plugin-react-swc";
import tailwindcss from "@tailwindcss/vite";

//
// Dev server proxies the bridge backend so the browser talks to one
// origin. In production the backend serves the built dist/ directly, so
// no proxy is needed there.
//

export default defineConfig({
  plugins: [react(), tailwindcss()],
  server: {
    port: 5273,
    proxy: {
      "/api": { target: "http://127.0.0.1:8599", changeOrigin: true },
      "/ws": { target: "ws://127.0.0.1:8599", ws: true },
    },
  },
});
