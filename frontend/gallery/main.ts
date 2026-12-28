// 预览与生产入口使用相同样式顺序，不初始化宿主。@author Andersen
import { createApp } from "vue";
import Gallery from "./Gallery.vue";
import "../src/shared/theme/style.css";
import "../src/shared/theme/desktop.css";
import "../src/features/compose/writing.css";
import "../src/features/settings/settings.css";
import "../src/shared/ui/popovers";
import "../src/shared/theme/foundation.css";
import "../src/layouts/shell.css";
import "../src/features/settings/navigation.css";
createApp(Gallery).mount("#app");
