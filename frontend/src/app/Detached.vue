<script setup lang="ts">
import { plainKey } from "../shared/composables/keyboard";
import StatusFeedback from "../layouts/StatusFeedback.vue";
import TitleBar from "../layouts/TitleBar.vue";
// 独立窗口只持有助手所需状态。设置、添加邮件及写信返回主窗口处理。@author Andersen
import { ref, shallowRef, nextTick, onMounted } from "vue";
import { call, theme, initial, error, warn } from "../bridge";
import ChoiceLayer from "../shared/ui/ChoiceLayer.vue";
import Assistant from "../features/assistant/Assistant.vue";
import { connect, type DockEvent } from "../platform/dock";
const current = shallowRef<DockEvent>(),
  panel = ref<InstanceType<typeof Assistant>>();
function send(kind: string, value?: string, index?: number) {
  return call("fromAssistant", { kind, value, index });
}
async function dock() {
  await call("fromAssistant", { kind: "dock", state: panel.value?.snapshot() });
  await call("hideAssistant");
}
onMounted(() =>
  connect(async (data) => {
    if (data.prefs) {
      initial.value = data.prefs;
      document.documentElement.lang = data.prefs.lang;
    }
    if (data.kind === "theme") return;
    if (data.kind === "append") {
      if (data.attached)
        await panel.value?.appendMails(data.attached).catch(warn);
      return;
    }
    current.value = data;
    await nextTick();
    if (data.state) {
      panel.value?.restore(data.state);
      await nextTick();
      // 只有首次接收或恢复停靠会话才定位输入框，主题更新和追加邮件不改变焦点。
      if (
        current.value === data &&
        !document.querySelector('[aria-modal="true"]')
      )
        panel.value?.focusCurrent();
    }
  }).catch(warn),
);
</script>
<template>
  <main
    class="floating"
    :data-dark="theme.colorScheme === 'dark' ? '' : undefined"
    :style="theme"
    @keydown.esc="plainKey($event) && !$event.repeat && panel?.stopGuide()"
  >
    <TitleBar v-if="initial?.platform?.startsWith('windows')" detached
      ><div class="grow"
    /></TitleBar>
    <ChoiceLayer /><Assistant
      v-if="initial && current"
      ref="panel"
      detached
      :page="current.page || ''"
      :guide-topic="current.help?.topic"
      :guide-provider="current.help?.provider"
      :row="current.row"
      :attached="current.attached"
      :action="current.action ?? { kind: '', id: 0 }"
      @detach="dock"
      @close="call('hideAssistant')"
      @settings="send('settings')"
      @tool="send('tool', $event)"
      :current="current.current"
      @bindings="call('fromAssistant', { kind: 'bindings', attached: $event })"
      @reply="
        call('fromAssistant', {
          kind: 'reply',
          value: $event,
          row: current.row,
        })
      "
    />
    <StatusFeedback v-if="error" class="detached-error" />
  </main>
</template>

<style scoped>
.floating > .assistant {
  flex: 1 1 auto;
  min-height: 0;
  height: auto;
  overflow-y: auto;
  overscroll-behavior: contain;
}
.floating > .detached-error {
  text-align: left;
  padding: 0 12px;
}
</style>
