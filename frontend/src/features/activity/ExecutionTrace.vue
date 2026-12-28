<script setup lang="ts">
// 时间、状态和处理详情按列对齐，窄窗口中处理详情独占一行。@author Andersen
import { statuses, runTime, runTone, display } from "./execution";
import StatusLabel from "../../shared/ui/StatusLabel.vue";
import type { RecordItem } from "./records";
defineProps<{ events: NonNullable<RecordItem["events"]>; run: boolean }>();
</script>
<template>
  <div class="run-steps">
    <div v-for="([at, a, b], j) in events" :key="j" class="run-step">
      <time :title="display(at)">{{ runTime(at) }}</time>
      <StatusLabel class="run-state" :tone="run ? runTone(a) : 'sub'">{{
        run ? (statuses[a] ?? a) : a
      }}</StatusLabel>
      <span>{{ b }}</span>
    </div>
  </div>
</template>
<style scoped>
.run-step time {
  color: var(--dim);
  font-variant-numeric: tabular-nums;
  white-space: nowrap;
}
.run-steps {
  display: grid;
}
.run-step {
  display: grid;
  grid-template-columns: max-content minmax(58px, max-content) minmax(0, 1fr);
  gap: 8px;
  font-size: 13px;
  padding: 6px 0;
  line-height: 1.5;
  color: var(--sub);
  overflow-wrap: anywhere;
}
@container (max-width:490px) {
  .run-step {
    grid-template-columns: auto 1fr;
    gap: 4px 10px;
  }
  .run-step span:last-child {
    grid-column: 1 / -1;
  }
}

.run-state {
  white-space: nowrap;
  display: inline-flex;
  align-items: baseline;
  gap: 6px;
  font-weight: 500;
}
.run-state:before {
  content: "";
  display: inline-block;
  width: 7px;
  height: 7px;
  border-radius: 50%;
  background: currentColor;
  flex: none;
}
.run-step + .run-step {
  border-top: 1px solid var(--edge);
}
</style>
