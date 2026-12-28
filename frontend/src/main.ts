// @author Andersen
import { createApp } from "vue";
import App from "./app/App.vue";
import "./shared/theme/style.css";
import "./shared/theme/desktop.css";
import "./features/compose/writing.css";
import "./features/settings/settings.css";
import "./shared/ui/popovers";
import "./shared/theme/foundation.css";
import "./layouts/shell.css";
import "./features/settings/navigation.css";
import { warn } from "./bridge";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { isTauri } from "@tauri-apps/api/core";
import Detached from "./app/Detached.vue";
import { installDesktopInput } from "./platform/desktopInput";
installDesktopInput();
const app = createApp(
  isTauri() && getCurrentWindow().label === "assistant" ? Detached : App,
);
app.config.errorHandler = warn;
app.mount("#app");
