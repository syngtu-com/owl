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
import { initial, pulse, t, call } from "../../bridge";
// 使用本地图标标明目标类型；外部链接仍由宿主白名单处理。
const destinations = {
  site: Globe,
  license: FileText,
  source: CodeXml,
  commercial: Contact,
  third: BookOpen,
};
const props = defineProps<{ waiting: boolean }>();
const emit = defineEmits<{ update: [boolean?]; toggle: [Event] }>();
const prefs = computed(() => initial.value!);
const status = computed(() => {
  if (props.waiting) return t("正在检查更新…", "Checking for updates…");
  if (pulse.value.updateError) return pulse.value.updateError;
  if (pulse.value.update)
    return t("发现新版本 ", "New version ") + pulse.value.update;
  return pulse.value.checked
    ? t("当前已是最新版本", "Up to date")
    : t("尚未检查更新", "Updates have not been checked");
});
</script>
<template>
  <section class="about-panel stack">
    <div class="welcome">
      <img src="../../../../assets/owl.png" alt="" width="92" height="92" />
      <h1>{{ prefs.name }}</h1>
      <small>{{ t("中文桌面邮件客户端", "Desktop email client") }}</small>
    </div>
    <div class="panel version-check">
      <div class="bar wrap">
        <b class="grow">{{ t("软件更新", "Software update") }}</b>
        <button @click="call('destination', { id: 'releases' })">
          <ExternalLink aria-hidden="true" />{{ t("发布页", "Releases") }}
        </button>
        <button class="outline" :disabled="waiting" @click="emit('update')">
          <RefreshCw aria-hidden="true" />{{
            pulse.checked
              ? t("再次检查", "Check again")
              : t("检查更新", "Check for updates")
          }}
        </button>
        <button
          v-if="pulse.update && !prefs.debug"
          class="primary"
          :disabled="waiting"
          @click="emit('update', true)"
        >
          <CloudDownload aria-hidden="true" />{{ t("安装更新", "Install") }}
          {{ pulse.update }}
        </button>
      </div>
      <small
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
        />{{ t("自动检查更新", "Check automatically") }}</label
      >
    </div>
    <div class="panel rows about-facts">
      <label
        ><span class="bar"
          ><Package aria-hidden="true" />{{ t("版本", "Version") }}</span
        ><b>{{ prefs.version }}</b></label
      >
      <label
        ><span class="bar"
          ><Monitor aria-hidden="true" />{{ t("运行平台", "Platform") }}</span
        ><b>{{ prefs.platform }}</b></label
      >
      <label
        ><span class="bar"
          ><Building2 aria-hidden="true" />{{ t("软件作者", "Author") }}</span
        ><b>方寸星图</b></label
      >
      <label
        ><span class="bar"
          ><Scale aria-hidden="true" />{{
            t("许可（二选一）", "License")
          }}</span
        ><b>PolyForm Noncommercial / Internal Use 1.0.0</b></label
      >
    </div>
    <div class="about-links">
      <small>© 2026 四川方寸星图科技有限公司</small>
      <div class="bar wrap">
        <button
          v-for="(v, k) in {
            site: 'www.syngtu.com',
            license: t('使用许可', 'Terms'),
            source: t('查看源码', 'Source'),
            commercial: t('商业授权', 'Commercial'),
            third: t('第三方许可', 'Third party'),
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
