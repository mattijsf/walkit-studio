import fs from "node:fs";
import path from "node:path";
import { defineConfig } from "vite";
import react from "@vitejs/plugin-react";
import tailwindcss from "@tailwindcss/vite";

const pkgDir = path.resolve(__dirname, "../pkg");

export default defineConfig({
  plugins: [
    react(),
    tailwindcss(),
    {
      name: "walkit-studio-wasm-pkg",
      configureServer(server) {
        server.middlewares.use((req, res, next) => {
          const url = req.url?.split("?")[0] ?? "";
          const match = url.match(/^(?:\/walkit-studio)?\/pkg\/([^/]+)$/);
          if (match) {
            const filePath = path.join(pkgDir, match[1]);
            if (fs.existsSync(filePath) && fs.statSync(filePath).isFile()) {
              const ext = path.extname(filePath).toLowerCase();
              if (ext === ".js") {
                res.setHeader("Content-Type", "application/javascript; charset=utf-8");
              } else if (ext === ".wasm") {
                res.setHeader("Content-Type", "application/wasm");
              }
              res.end(fs.readFileSync(filePath));
              return;
            }
          }
          next();
        });
      },
      writeBundle(options) {
        const outDir = options.dir || path.resolve(__dirname, "dist");
        const dest = path.join(outDir, "pkg");
        if (fs.existsSync(pkgDir)) {
          fs.mkdirSync(dest, { recursive: true });
          for (const entry of fs.readdirSync(pkgDir)) {
            if (entry === ".gitignore") continue;
            fs.copyFileSync(path.join(pkgDir, entry), path.join(dest, entry));
          }
        }
      },
    },
  ],
  server: {
    port: 5173,
    fs: {
      allow: [".."],
    },
  },
  build: {
    target: "es2022",
    sourcemap: false,
    emptyOutDir: true,
  },
});
