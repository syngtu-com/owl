// 开发专用入口，只监听本机，不改动 Tauri 的生产构建。@author Andersen
import { createServer } from "vite";
import { resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { palettes } from "./palettes.mjs";
export async function gallery() {
  const server = await createServer({
    server: {
      host: "127.0.0.1",
      port: 0,
      fs: { allow: [resolve("."), resolve("../assets")] },
    },
    define: { __OWL_GALLERY_PALETTES__: JSON.stringify(palettes) },
  });
  await server.listen();
  return server;
}
if (fileURLToPath(import.meta.url) === process.argv[1]) {
  const server = await gallery();
  console.log(server.resolvedUrls.local[0] + "gallery.html");
}
