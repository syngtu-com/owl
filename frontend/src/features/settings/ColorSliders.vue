<script setup lang="ts">
// 在 sRGB 与 HSL 间切换。拖动时保留色相，避免灰色或取整使滑块跳动。@author Andersen
import { reactive, watch } from "vue";
import { msg } from "../../bridge";
defineProps<{ label: string }>();
const color = defineModel<string>("color", { required: true }),
  alpha = defineModel<number>("alpha", { required: true });
const hsl = reactive({ h: 0, s: 0, l: 0 });
let emitted = "";
watch(
  color,
  (value) => {
    if (value === emitted) return;
    const [r, g, b] = [1, 3, 5].map(
      (i) => parseInt(value.slice(i, i + 2), 16) / 255,
    );
    const top = Math.max(r, g, b),
      low = Math.min(r, g, b),
      delta = top - low,
      l = (top + low) / 2;
    if (delta > 0)
      hsl.h = Math.round(
        ((top === r
          ? (g - b) / delta
          : top === g
            ? 2 + (b - r) / delta
            : 4 + (r - g) / delta) *
          60 +
          360) %
          360,
      );
    hsl.s = delta ? Math.round((100 * delta) / (1 - Math.abs(2 * l - 1))) : 0;
    hsl.l = Math.round(100 * l);
  },
  { immediate: true },
);
function adjust(key: keyof typeof hsl, e: Event) {
  hsl[key] = Number((e.target as HTMLInputElement).value);
  const l = hsl.l / 100,
    a = (hsl.s / 100) * Math.min(l, 1 - l);
  emitted =
    "#" +
    [0, 8, 4]
      .map((n) => {
        const k = (n + hsl.h / 30) % 12;
        return Math.round(
          255 * (l - a * Math.max(-1, Math.min(k - 3, 9 - k, 1))),
        )
          .toString(16)
          .padStart(2, "0");
      })
      .join("");
  color.value = emitted;
}
</script>
<template>
  <div class="hsla">
    <b>{{ label }}</b>
    <label
      v-for="(name, k) in {
        h: msg('ui.settings.hue'),
        s: msg('ui.settings.saturation'),
        l: msg('ui.settings.lightness'),
      }"
      >{{ name }} {{ hsl[k] }}{{ k === "h" ? "°" : "%"
      }}<input
        type="range"
        :max="k === 'h' ? 360 : 100"
        :value="hsl[k]"
        @input="adjust(k, $event)"
    /></label>
    <label
      >{{ msg("ui.settings.opacity") }}
      {{ Math.round((alpha / 255) * 100) }}%<input
        type="range"
        max="255"
        v-model.number="alpha"
    /></label>
  </div>
</template>
<style scoped>
.hsla {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  align-items: center;
  gap: 14px;
  width: 100%;
  padding: 10px 0;
  border-top: 1px solid var(--line);
}
.hsla label {
  flex: 1;
  min-width: 0;
  display: grid;
  font-size: 12px;
}
.settings .hsla label input[type="range"] {
  min-width: 0;
  width: 100%;
  height: 18px;
  padding: 0;
}

.hsla b {
  grid-column: 1/-1;
  color: var(--accent);
}
.settings .hsla label {
  display: grid;
  gap: 8px;
  grid-template-columns: minmax(0, 1fr);
  font-variant-numeric: tabular-nums;
}
.settings .hsla label input[type="range"] {
  max-width: none;
  margin: 0;
  accent-color: var(--accent);
  cursor: pointer;
}
@container (max-width:640px) {
  .hsla {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}
</style>
