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
import { computed } from "vue";
import type { MailTrace } from "../../bridge";
import { date, t } from "../../bridge";
import ExecutionTrace from "../activity/ExecutionTrace.vue";
import { runTone, statuses } from "../activity/execution";
import StatusLabel from "../../shared/ui/StatusLabel.vue";
const props = defineProps<{ trace: MailTrace }>();
defineEmits<{ activity: [string] }>();
const tone = computed(() => runTone(props.trace.state));
</script>
<template>
  <details class="mail-trace" :key="trace.run">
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
      <ExecutionTrace :events="trace.events" :run="true" />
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
