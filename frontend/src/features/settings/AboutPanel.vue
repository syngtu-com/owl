<script setup lang="ts">
// 版本和检查结果只取自主进程，开发版不提供安装操作。@author Andersen
import { computed } from "vue";
import {
  ExternalLink,
  CircleAlert,
  CircleCheck,
  CloudDownload,
  RefreshCw,
  FileText,
  Globe,
  CodeXml,
  Contact,
  BookOpen,
  Package,
  Monitor,
  Building2,
  Scale,
} from "lucide-vue-next";
import { initial, pulse, call, errorText, msg } from "../../bridge";
// 使用本地图标标明目标类型；外部链接仍由宿主白名单处理。
const destinations = {
  site: Globe,
  license: FileText,
  source: CodeXml,
  commercial: Contact,
  third: BookOpen,
};
const props = defineProps<{
  waiting: boolean;
  /** 区分版本检查、明确请求的安装和安装前状态变化。 */
  installPhase: "idle" | "preparing" | "interrupted";
}>();
const emit = defineEmits<{ update: [boolean?]; toggle: [Event] }>();
const prefs = computed(() => initial.value!);
// 与底栏错误的可见性无关。同步或编辑结束后，按宿主心跳恢复按钮，不自动安装。
const block = computed(() =>
  pulse.value.update && !prefs.value.debug
    ? pulse.value.updateBlock || (pulse.value.syncing ? "error.updateSync" : null)
    : null,
);
const status = computed(() => {
  if (props.installPhase === "preparing")
    return msg("ui.settings.preparingUpdate");
  if (props.waiting) return msg("ui.settings.checkingForUpdates");
  if (pulse.value.updateError)
    return errorText({ code: pulse.value.updateError });
  if (block.value) return errorText({ code: block.value });
  if (pulse.value.update && props.installPhase === "interrupted")
    return msg("ui.settings.installAgain");
  if (pulse.value.update)
    return msg("ui.settings.newVersion") + pulse.value.update;
  return pulse.value.checked
    ? msg("ui.settings.upToDate")
    : msg("ui.settings.updatesHaveNotBeenChecked");
});
</script>
<template>
  <section class="about-panel stack">
    <div class="welcome">
      <img src="../../../../assets/owl.png" alt="" width="92" height="92" />
      <h1>{{ prefs.name }}</h1>
      <small>{{ msg("ui.settings.desktopEmailClient") }}</small>
    </div>
    <div class="panel version-check">
      <div class="bar wrap">
        <b class="grow">{{ msg("ui.settings.softwareUpdate") }}</b>
        <button @click="call('destination', { id: 'releases' })">
          <ExternalLink aria-hidden="true" />{{ msg("ui.settings.releases") }}
        </button>
        <button class="outline" :disabled="waiting" @click="emit('update')">
          <RefreshCw aria-hidden="true" />{{
            pulse.checked
              ? msg("ui.settings.checkAgain")
              : msg("ui.settings.checkForUpdates")
          }}
        </button>
        <button
          v-if="pulse.update && !prefs.debug"
          class="primary"
          :disabled="waiting || !!block"
          aria-describedby="update-status"
          @click="emit('update', true)"
        >
          <CloudDownload aria-hidden="true" />{{ msg("ui.settings.install") }}
          {{ pulse.update }}
        </button>
      </div>
      <small
        id="update-status"
        role="status"
        class="bar update-status"
        :class="{ 'update-failed': !waiting && pulse.updateError }"
      >
        <component
          :is="
            waiting
              ? RefreshCw
              : pulse.updateError
                ? CircleAlert
                : pulse.update
                  ? CloudDownload
                  : pulse.checked
                    ? CircleCheck
                    : Package
          "
          aria-hidden="true"
        />{{ status }}</small
      >
      <label
        ><input
          type="checkbox"
          :checked="prefs.auto"
          @change="emit('toggle', $event)"
        />{{ msg("ui.settings.checkAutomatically") }}</label
      >
    </div>
    <div class="panel rows about-facts">
      <label
        ><span class="bar"
          ><Package aria-hidden="true" />{{ msg("ui.settings.version") }}</span
        ><b>{{ prefs.version }}</b></label
      >
      <label
        ><span class="bar"
          ><Monitor aria-hidden="true" />{{ msg("ui.settings.platform") }}</span
        ><b>{{ prefs.platform }}</b></label
      >
      <label
        ><span class="bar"
          ><Building2 aria-hidden="true" />{{ msg("ui.settings.author") }}</span
        ><b>方寸星图</b></label
      >
      <label
        ><span class="bar"
          ><Scale aria-hidden="true" />{{ msg("ui.settings.license") }}</span
        ><b>PolyForm Noncommercial / Internal Use 1.0.0</b></label
      >
    </div>
    <div class="about-links">
      <small>© 2026 四川方寸星图科技有限公司</small>
      <div class="bar wrap">
        <button
          v-for="(v, k) in {
            site: 'www.syngtu.com',
            license: msg('ui.settings.terms'),
            source: msg('ui.settings.source'),
            commercial: msg('ui.settings.commercial'),
            third: msg('ui.settings.thirdParty'),
          }"
          :key="k"
          @click="call('destination', { id: k })"
        >
          <component :is="destinations[k]" aria-hidden="true" />{{ v }}
        </button>
      </div>
    </div>
  </section>
</template>

<style scoped>
.settings .about-panel .version-check {
  gap: 10px;
}
.settings .about-panel .version-check button {
  min-height: 34px;
  padding: 6px 10px;
}
.version-check > .bar:first-child {
  gap: 8px;
}
.settings .version-check .update-status {
  gap: 8px;
  color: var(--sub);
  font-size: 13px;
  overflow-wrap: anywhere;
}
.update-status svg {
  color: var(--accent);
  flex: none;
}
.update-status.update-failed svg {
  color: var(--error);
}
.settings .about-panel .about-facts label {
  min-height: 46px;
  gap: 12px;
}
.about-facts .bar {
  flex: none;
  gap: 9px;
}
.about-facts .bar svg {
  color: var(--dim);
}
.about-facts label b {
  overflow-wrap: anywhere;
  user-select: text;
}
@container (max-width:460px) {
  .version-check > .bar b {
    flex-basis: 100%;
  }
  .about-facts label {
    flex-wrap: wrap;
  }
  .about-facts label b {
    margin-left: auto;
  }
}
</style>
