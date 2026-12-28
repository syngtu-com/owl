// 仅编译本地资源，禁止页面依赖外部 CDN。@author Andersen
import vue from "@vitejs/plugin-vue";
import { defineConfig } from "vite";
export default defineConfig({
  plugins: [vue()],
  base: "./",
  build: { target: ["safari16", "chrome105"] },
});
