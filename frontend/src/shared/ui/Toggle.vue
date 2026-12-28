<script setup lang="ts">
// 保留原生键盘和表单语义。异步授权结束前显示已确认的值，避免先行显示成功。@author Andersen
const props = defineProps<{ modelValue: boolean; label: string }>();
const emit = defineEmits<{ "update:modelValue": [boolean] }>();
function request(event: Event) {
  const field = event.currentTarget as HTMLInputElement;
  const requested = field.checked;
  field.checked = props.modelValue;
  emit("update:modelValue", requested);
}
</script>
<template>
  <input
    type="checkbox"
    role="switch"
    :aria-label="label"
    :checked="modelValue"
    @change="request"
  />
</template>
