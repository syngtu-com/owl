<script setup lang="ts">
// 仅开发页构造最小主题上下文。交互使用本地样例，不访问邮箱或调用宿主。@author Andersen
import { ref, computed } from "vue";
import {
  Mail,
  Ellipsis,
  Archive,
  CheckCircle,
  CircleAlert,
  Inbox,
  RefreshCw,
  XCircle,
} from "lucide-vue-next";
import type { Roles } from "../src/platform/contracts";
import { themeStyle, skins } from "../src/shared/theme/palette";
import ActionMenu from "../src/shared/ui/ActionMenu.vue";
import ChoiceLayer from "../src/shared/ui/ChoiceLayer.vue";
import EmptyState from "../src/shared/ui/EmptyState.vue";
import IconButton from "../src/shared/ui/IconButton.vue";
import SettingsGroup from "../src/shared/ui/SettingsGroup.vue";
import SettingsRow from "../src/shared/ui/SettingsRow.vue";
import SplitHandle from "../src/shared/ui/SplitHandle.vue";
import StatusLabel from "../src/shared/ui/StatusLabel.vue";
import Toggle from "../src/shared/ui/Toggle.vue";
import ProviderMark from "../src/shared/icons/ProviderMark.vue";
declare const __OWL_GALLERY_PALETTES__: Record<string, Roles>;
const palettes = __OWL_GALLERY_PALETTES__;
const skin = ref("night"),
  alerts = ref(true),
  width = ref(228),
  provider = ref("OpenAI"),
  confirm = ref<HTMLDialogElement>();
const statuses = [
  ["success", "已完成", CheckCircle, "收取邮件"],
  ["info", "提交中", RefreshCw, "标为已读"],
  ["star", "需核对", CircleAlert, "服务商联动"],
  ["error", "未完成", XCircle, "模型调用"],
] as const;
const theme = computed(() => themeStyle(palettes[skin.value]));
function reset() {
  skin.value = "night";
  alerts.value = true;
  width.value = 228;
  provider.value = "OpenAI";
  confirm.value?.close();
}
</script>
<template>
  <main :style="theme" class="sample">
    <ChoiceLayer />
    <header class="bar">
      <Mail />
      <h1 class="grow">Owl <span>组件预览</span></h1>
      <small>本地样例</small>
      <ActionMenu label="预览选项"
        ><template #trigger="{ show, open }"
          ><IconButton label="预览选项" :pressed="open" @click="show($event)"
            ><Ellipsis /></IconButton
        ></template>
        <button role="menuitem" @click="confirm?.showModal()">
          重置预览
        </button></ActionMenu
      >
    </header>
    <div class="canvas">
      <nav aria-label="内置外观">
        <button
          v-for="(p, k) in palettes"
          :key="k"
          :aria-pressed="skin === k"
          :class="{ active: skin === k }"
          @click="skin = k"
        >
          <i :style="{ background: p.accent }" />{{
            skins[k as keyof typeof skins]
          }}
        </button>
      </nav>
      <h2>邮箱与模型</h2>
      <SettingsGroup label="邮箱与模型">
        <SettingsRow title="未读邮件通知" hint="收到新邮件时提醒我"
          ><Toggle label="未读邮件通知" v-model="alerts"
        /></SettingsRow>
        <SettingsRow title="接入供应商"
          ><span class="bar"
            ><ProviderMark :provider="provider" /><select
              data-providers
              aria-label="接入供应商"
              v-model="provider"
            >
              <option
                v-for="name in [
                  'OpenAI',
                  'DeepSeek',
                  '豆包',
                  '通义千问',
                  '自定义',
                ]"
                :key="name"
                :data-provider-icon="name"
              >
                {{ name }}
              </option>
            </select></span
          ></SettingsRow
        >
      </SettingsGroup>
      <h2>执行记录</h2>
      <div class="panel demo">
        <div :style="{ width: width + 'px' }">
          <div
            v-for="[tone, label, icon, action] in statuses"
            :key="tone"
            class="bar record"
          >
            <StatusLabel :tone="tone"><component :is="icon" /></StatusLabel
            ><span class="grow">{{ action }}</span
            ><StatusLabel :tone="tone">{{ label }}</StatusLabel>
          </div>
        </div>
        <SplitHandle
          class="divider"
          label="记录栏宽度"
          v-model="width"
          :min="204"
          :max="360"
          :fallback="228"
          @reset="width = 228"
        />
        <EmptyState title="选择一条记录" hint="查看执行过程与关联邮件"
          ><template #icon><Inbox /></template
        ></EmptyState>
      </div>
      <footer class="bar">
        <small class="grow">拖动分栏线或按方向键调整宽度，双击恢复。</small
        ><button disabled><Archive />归档</button
        ><button class="primary" @click="confirm?.showModal()">重置预览</button>
      </footer>
    </div>
    <dialog ref="confirm" aria-label="重置预览">
      <h2>恢复默认预览？</h2>
      <p>只会重置这个页面中的样例。</p>
      <footer class="bar">
        <button autofocus @click="confirm?.close()">取消</button
        ><button class="primary" @click="reset">恢复默认</button>
      </footer>
    </dialog>
  </main>
</template>
<style scoped>
.sample {
  overflow: auto;
}
header {
  height: 46px;
  flex: none;
  padding: 0 16px;
  background: var(--bar);
  border-bottom: 1px solid var(--edge);
}
header h1 {
  font-size: 16px;
}
header h1 span {
  margin-left: 6px;
  font-size: 13px;
  font-weight: 500;
  color: var(--sub);
}
.canvas {
  width: min(100%, 820px);
  margin: 0 auto;
  padding: 28px 24px;
}
nav {
  display: flex;
  flex-wrap: wrap;
  gap: 6px;
}
nav i {
  display: inline-block;
  width: 10px;
  height: 10px;
  border-radius: 50%;
  margin-right: 5px;
  box-shadow: 0 0 0 1px var(--edge);
}
h2 {
  font-size: 16px;
  margin: 24px 0 10px;
}
.panel {
  border-radius: var(--radius-panel);
  background: var(--list);
  border: 1px solid var(--edge);
  padding: 0 16px;
}
.settings-row {
  min-height: 56px;
}
.settings-row + .settings-row,
.record + .record {
  border-top: 1px solid var(--edge);
}
select {
  width: 156px;
}
.demo {
  display: flex;
  gap: 14px;
}
.record {
  height: 52px;
  gap: 8px;
}
.record svg {
  display: block;
}
.divider {
  width: 7px;
  cursor: col-resize;
  background: linear-gradient(
    to right,
    transparent 3px,
    var(--edge) 3px 4px,
    transparent 4px
  );
}
.divider:is(:hover, :focus-visible) {
  background: var(--selected);
}
.empty-state {
  flex: 1;
  align-self: center;
}
footer {
  margin-top: 18px;
  justify-content: flex-end;
}
dialog h2 {
  margin-top: 0;
}
</style>
