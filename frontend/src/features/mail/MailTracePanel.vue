<script setup lang="ts">
// 不在阅读器重放任务或写回，实际核对仍需进入有权限检查的执行记录。@author Andersen
import {
  ChevronDown,
  ScrollText,
  CircleAlert,
  CircleCheck,
  CircleX,
  Clock,
} from "lucide-vue-next";
import { computed, ref, watch } from "vue";
import type { MailTrace } from "../../bridge";
import { call, date, t } from "../../bridge";
import ExecutionTrace from "../activity/ExecutionTrace.vue";
import { runTone, statuses } from "../activity/execution";
import StatusLabel from "../../shared/ui/StatusLabel.vue";
const props = defineProps<{
  trace: MailTrace;
  mailKey: { owner: string; id: string };
}>();
defineEmits<{ activity: [string] }>();
const tone = computed(() => runTone(props.trace.state));
// 只在展开期间保留最近 32 步，旧任务响应不能覆盖新任务。
const opened = ref(false),
  retry = ref(0),
  failed = ref(false);
const events = ref<MailTrace["events"]>();
watch(
  [opened, retry, () => props.trace],
  async ([open, , trace], _, cleanup) => {
    let current = true;
    cleanup(() => {
      current = false;
    });
    events.value = trace.events;
    failed.value = false;
    if (!open || events.value) return;
    try {
      const rows = await call<NonNullable<MailTrace["events"]>>("config", {
        page: "mailTrace",
        ...props.mailKey,
        run: trace.run,
      });
      if (current) events.value = rows;
    } catch {
      if (current) failed.value = true;
    }
  },
);
</script>
<template>
  <details
    class="mail-trace"
    :key="trace.run"
    @toggle="opened = ($event.currentTarget as HTMLDetailsElement).open"
  >
    <summary>
      <StatusLabel :tone="tone" class="bar"
        ><component
          :is="
            tone === 'success'
              ? CircleCheck
              : tone === 'error'
                ? CircleX
                : tone === 'star'
                  ? CircleAlert
                  : Clock
          "
        />{{ statuses[trace.state] ?? trace.state }}</StatusLabel
      >
      <span class="grow ellipsis">{{ trace.label }}</span><small>{{
        t("处理记录", "Processing history")
      }}</small
      ><ChevronDown />
    </summary>
    <div class="stack">
      <small
        >{{ t("最近一次处理", "Latest operation") }} ·
        {{ date(trace.updated, true) }}</small
      >
      <ExecutionTrace v-if="events" :events="events" :run="true" />
      <button v-else-if="failed" @click="retry++">
        {{ t("重新读取处理记录", "Reload processing history") }}
      </button>
      <small v-else role="status">{{
        t("正在读取处理记录…", "Loading processing history…")
      }}</small>
      <small v-if="trace.state === 'uncertain'">{{
        t(
          "服务商尚未确认，请先核对远端结果。",
          "Check the provider before retrying.",
        )
      }}</small>
      <button @click="$emit('activity', trace.run)">
        <ScrollText />{{ t("查看活动记录", "View activity") }}
      </button>
    </div>
  </details>
</template>
<style scoped>
.mail-trace {
  border: 1px solid var(--edge);
  border-radius: var(--radius-panel);
  background: var(--list);
  container-type: inline-size;
}
summary {
  padding: 7px 10px;
  gap: 9px;
}
summary:before {
  display: none;
}
summary > svg {
  color: var(--dim);
}
details[open] summary > svg {
  transform: rotate(180deg);
}
.stack {
  gap: 10px;
  margin: 0 12px;
  padding: 10px 0;
  border-top: 1px solid var(--edge);
}
button {
  align-self: flex-start;
}
@container (max-width:290px) {
  summary small {
    display: none;
  }
}
</style>
