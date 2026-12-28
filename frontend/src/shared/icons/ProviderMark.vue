<script setup lang="ts">
// 与密钥列表共用本机图标，模型名称和自定义地址不会参与资源加载。@author Andersen
import { computed } from "vue";
import { Sparkles, Plug } from "lucide-vue-next";
const props = defineProps<{ provider: string }>();
const icons = import.meta.glob("../../../../assets/providers/*.svg", {
  eager: true,
  import: "default",
}) as Record<string, string>;
const url = computed(() => {
  const name = props.provider?.toLowerCase();
  const id = name === "通义千问" ? "qwen" : name === "豆包" ? "doubao" : name;
  const icon = icons["../../../../assets/providers/" + id + ".svg"];
  return icon ? "url(" + JSON.stringify(icon) + ")" : "";
});
</script>
<template>
  <i
    v-if="url"
    aria-hidden="true"
    class="provider-mark"
    :style="{ maskImage: url, WebkitMaskImage: url }"
  /><Plug v-else-if="provider === '自定义' || provider === 'Custom'" /><Sparkles
    v-else
  />
</template>
