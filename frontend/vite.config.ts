// 仅编译本地资源，禁止页面依赖外部 CDN。@author Andersen
import vue from "@vitejs/plugin-vue";
import { defineConfig } from "vite";
export default defineConfig({
  plugins: [vue()],
  base: "./",
  build: { target: ["safari16", "chrome105"],
    // 独立缓存内置语言表，首屏同步加载，切换语言不发起外部请求。
    rollupOptions:{output:{manualChunks(id){if(id.endsWith("/shared/i18n/generated.ts"))return "locales";}}}
  },
});
