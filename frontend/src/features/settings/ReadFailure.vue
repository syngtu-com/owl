<script setup lang="ts">
// 重试仅重新读取设置，不能重新执行审批、清理、验证或写入动作。@author Andersen
import { CircleAlert, RefreshCw } from "lucide-vue-next";
import { msg } from "../../bridge";
defineEmits<{ retry: [] }>();
</script>
<template>
  <div class="panel bar wrap read-failure" role="status">
    <CircleAlert aria-hidden="true" /><small class="grow">{{
      msg("ui.settings.couldNotLoadTheLatestSettingsRetry")
    }}</small>
    <button class="outline" @click="$emit('retry')">
      <RefreshCw aria-hidden="true" />{{ msg("ui.settings.reload") }}
    </button>
  </div>
</template>
<style scoped>
.read-failure > svg {
  color: var(--star);
}
.read-failure small {
  min-width: min(150px, 100%);
}
</style>
