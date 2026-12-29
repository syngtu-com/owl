<script setup lang="ts">
import { languages } from "../../shared/i18n";
import { confirmEnter } from "../../shared/composables/keyboard";
import SegmentGroup from "../../shared/ui/SegmentGroup.vue";
// 主题与自定义色板草稿独立于设置导航。预览不写入用户偏好。@author Andersen
import { computed, ref, reactive, watch } from "vue";
import {
  Moon,
  Sun,
  Monitor,
  Languages,
  List,
  Sparkles,
  Waves,
  Coffee,
  X,
  Check,
  Palette as Swatches,
} from "lucide-vue-next";
import {
  initial,
  msg,
  warn,
  save,
  call,
  palette,
  skins,
  editableColors,
  resolve,
  type Roles,
  type Palette,
  type Appearance,
} from "../../bridge";
import ColorSliders from "./ColorSliders.vue";
import SettingsGroup from "../../shared/ui/SettingsGroup.vue";
import SettingsRow from "../../shared/ui/SettingsRow.vue";
// 预览只使用当前主题角色。图形描绘固定示意内容，不读取真实邮件、发件人或头像。
function miniature(p: Roles) {
  return {
    "--mini-side": p.side,
    "--mini-list": p.list,
    "--mini-page": p.page,
    "--mini-toolbar": p.bar,
    "--mini-ink": p.text,
    "--mini-dim": p.dim,
    "--mini-selected": p.selected,
    "--mini-edge": p.edge,
    "--mini-accent": p.accent,
    "--mini-on": p.on_accent,
  };
}
const prefs = computed(() => initial.value!);
// 写入失败时原地恢复已保存选项，允许重试，不重置主题草稿。
async function changeLanguage(event: Event) {
  const select = event.target as HTMLSelectElement;
  try {
    await save("lang", select.value);
  } catch {
    select.value = prefs.value.lang;
    warn(msg("error.languageSave"));
  }
}
const appearance = computed(() => prefs.value.appearance);
const showColors = ref(false);
const labels = computed(() => ({
  accent: msg("ui.settings.accent"),
  side: msg("ui.settings.sidebar"),
  list: msg("ui.settings.list"),
  page: msg("ui.settings.reader"),
}));
const custom = reactive<Palette>(editableColors());
const preview = ref<Roles>();
const channels = ["side", "list", "page", "accent"] as const;
const alpha = reactive({ side: 255, list: 255, page: 255, accent: 255 });
const editingColor = ref<keyof Palette>("accent");
function resetAlpha(saved = false) {
  for (const k of channels)
    alpha[k] =
      saved && appearance.value.custom ? appearance.value.custom[k] & 255 : 255;
}

const raw = () =>
  Object.fromEntries(
    channels.map((k) => [k, parseInt(custom[k].slice(1), 16) * 256 + alpha[k]]),
  ) as Record<keyof Palette, number>;
watch([custom, alpha, showColors], (_, __, cleanup) => {
  if (!showColors.value || !validColors.value) return;
  let cancelled = false;
  const timer = setTimeout(async () => {
    const roles = await call<Roles>("previewColors", { colors: raw() });
    if (!cancelled) preview.value = roles;
  }, 60);
  cleanup(() => {
    cancelled = true;
    clearTimeout(timer);
  });
});
function editColors() {
  if (!showColors.value) {
    Object.assign(custom, editableColors());
    resetAlpha(true);
    preview.value = undefined;
  }
  showColors.value = !showColors.value;
}
const validColors = computed(() =>
  channels.every((k) => /^#[0-9a-f]{6}$/i.test(custom[k])),
);
function look(patch: Partial<Appearance>) {
  return save("appearance", () => ({ ...appearance.value, ...patch }));
}
async function apply() {
  if (!validColors.value) return;
  await look({ custom: raw(), skin: "custom" });
  showColors.value = false;
}

// 仅合并当前字段；失败后复原到宿主上次成功写入的值。
async function toggleAvatar(e: Event) {
  const input = e.target as HTMLInputElement;
  try {
    await look({ hide_avatars: !input.checked });
  } catch (error) {
    input.checked = !appearance.value.hide_avatars;
    throw error;
  }
}
</script>
<template>
  <svg
    class="mini-library"
    width="0"
    height="0"
    aria-hidden="true"
    focusable="false"
  >
    <defs>
      <g id="owl-appearance-sample">
        <rect width="246" height="74" fill="var(--mini-page)" />
        <path d="M0 0H246V12H0Z" fill="var(--mini-toolbar)" />
        <g fill="var(--mini-dim)">
          <circle v-for="x in [6, 11, 16]" :key="x" :cx="x" cy="6" r="1.5" />
        </g>
        <rect
          x="85"
          y="3"
          width="76"
          height="6"
          rx="2"
          fill="var(--mini-list)"
          stroke="var(--mini-edge)"
        />
        <path
          d="M219 4h5m-5 3h5m6-3v4m-2-2h4m6-2 4 4m0-4-4 4"
          stroke="var(--mini-dim)"
          fill="none"
          stroke-width="1.2"
        />
        <rect y="12" width="51" height="62" fill="var(--mini-side)" />
        <rect x="51" y="12" width="80" height="62" fill="var(--mini-list)" />
        <path d="M0 12H246M51 12V74M131 12V74" stroke="var(--mini-edge)" />
        <rect
          x="5"
          y="17"
          width="41"
          height="9"
          rx="3"
          fill="var(--mini-accent)"
        />
        <path
          d="M17 21.5h17m-14-2-3 2 3 2"
          stroke="var(--mini-on)"
          stroke-width="1.5"
          stroke-linecap="round"
          fill="none"
        />
        <g
          v-for="n in 4"
          :key="n"
          :transform="'translate(6,' + (23 + n * 10) + ')'"
          :fill="n === 1 ? 'var(--mini-accent)' : 'var(--mini-dim)'"
        >
          <rect y="-2" width="5" height="4" rx="1" />
          <rect
            x="9"
            y="-1"
            :width="n === 2 ? 15 : n === 3 ? 25 : 20"
            height="2"
            rx="1"
          />
        </g>
        <g
          v-for="n in 3"
          :key="'row' + n"
          :transform="'translate(55,' + (n * 19 - 3) + ')'"
        >
          <rect
            v-if="n === 1"
            width="72"
            height="17"
            rx="3"
            fill="var(--mini-selected)"
          />
          <circle
            cx="9"
            cy="8.5"
            r="5"
            :fill="n === 1 ? 'var(--mini-accent)' : 'var(--mini-edge)'"
          />
          <path
            d="M18 6h24"
            stroke="var(--mini-ink)"
            stroke-width="2.5"
            stroke-linecap="round"
          />
          <path
            :d="'M18 11h' + (n === 2 ? 32 : 44)"
            stroke="var(--mini-dim)"
            stroke-width="2"
            stroke-linecap="round"
          />
          <circle
            v-if="n !== 2"
            cx="65"
            cy="5.5"
            r="1.5"
            fill="var(--mini-accent)"
          />
        </g>
        <g transform="translate(140,19)">
          <rect width="71" height="4" rx="2" fill="var(--mini-ink)" />
          <circle cx="5" cy="15" r="5" fill="var(--mini-accent)" />
          <path
            d="M14 13h22M14 17h42M1 27h91M1 32h80M1 37h61"
            stroke="var(--mini-dim)"
            stroke-width="2"
            stroke-linecap="round"
          />
          <rect y="43" width="30" height="7" rx="2" fill="var(--mini-accent)" />
          <path
            d="M9 46.5h12"
            stroke="var(--mini-on)"
            stroke-width="1.5"
            stroke-linecap="round"
          />
        </g>
      </g>
    </defs>
  </svg>
  <div class="skins" role="group" :aria-label="msg('ui.settings.chooseTheme')">
    <button
      v-for="(label, k) in skins"
      v-show="k !== 'custom' || appearance.custom"
      class="skin"
      :key="k"
      :aria-pressed="appearance.skin === k"
      :class="{ chosen: appearance.skin === k }"
      @click="look({ skin: k })"
    >
      <svg
        class="mini-owl swatches"
        viewBox="0 0 246 74"
        preserveAspectRatio="none"
        aria-hidden="true"
        focusable="false"
        :style="miniature(resolve(k))"
      >
        <use href="#owl-appearance-sample" />
      </svg>
      <div class="bar">
        <component
          :is="
            {
              night: Moon,
              snow: Sun,
              system: Monitor,
              violet: Sparkles,
              ocean: Waves,
              amber: Coffee,
              custom: Swatches,
            }[k]
          "
        /><b class="grow">{{ label }}</b
        ><span class="mini-chips" aria-hidden="true"
          ><span
            v-for="tone in ['side', 'selected', 'accent'] as const"
            :key="tone"
            :style="{ background: resolve(k)[tone] }"
        /></span>
        <Check v-if="appearance.skin === k" />
      </div>
    </button>
  </div>
  <div class="bar">
    <small class="grow">{{
      msg("ui.settings.systemSwitchesBetweenSnowAndNightMessage")
    }}</small><button
      class="palette-toggle"
      :class="showColors ? 'active' : 'outline'"
      :aria-expanded="showColors"
      @click="editColors()"
    >
      <Swatches />{{
        showColors
          ? msg("ui.settings.cancelEditing")
          : appearance.custom
            ? msg("ui.settings.editColors")
            : msg("ui.settings.newColors")
      }}
    </button>
  </div>
  <div v-if="showColors" class="panel stack palette-editor">
    <svg
      class="mini-owl swatches draft-colors"
      v-if="preview"
      viewBox="0 0 246 74"
      aria-hidden="true"
      focusable="false"
      :style="miniature(preview)"
    >
      <use href="#owl-appearance-sample" />
    </svg>
    <div class="bar wrap palette-title">
      <h3 class="grow">{{ msg("ui.settings.customColors") }}</h3>
      <select
        :aria-label="msg('ui.settings.usePresetColors')"
        @change="
          Object.assign(
            custom,
            palette(($event.target as HTMLSelectElement).value),
          );
          resetAlpha();
          ($event.target as HTMLSelectElement).selectedIndex = 0;
        "
      >
        <option value="" disabled selected>
          {{ msg("ui.settings.usePresetColors") }}
        </option>
        <option
          v-for="k in ['night', 'snow', 'ocean', 'amber', 'violet'] as const"
          :value="k"
        >
          {{ skins[k] }}
        </option>
      </select>
    </div>
    <div class="palette-fields">
      <div
        v-for="(v, k) in labels"
        :key="k"
        class="color-edit"
        :class="{ editing: editingColor === k }"
        @focusin="editingColor = k"
        @pointerdown="editingColor = k"
      >
        <button :aria-pressed="editingColor === k" @click="editingColor = k">
          {{ v }}<Check v-if="editingColor === k" />
        </button>
        <input
          type="color"
          :aria-label="v"
          :value="/^#[0-9a-f]{6}$/i.test(custom[k]) ? custom[k] : '#000000'"
          @input="custom[k] = ($event.target as HTMLInputElement).value"
        />
        <input
          type="text"
          class="hex"
          :aria-invalid="!/^#[0-9a-f]{6}$/i.test(custom[k])"
          :aria-label="v + ' HEX'"
          maxlength="7"
          v-model.trim="custom[k]"
          @keydown.enter="confirmEnter($event) && validColors && apply()"
          pattern="#[0-9a-fA-F]{6}"
          required
        />
      </div>
    </div>
    <ColorSliders
      v-if="validColors"
      :key="editingColor"
      :label="labels[editingColor]"
      v-model:color="custom[editingColor]"
      v-model:alpha="alpha[editingColor]"
    />
    <small v-if="!validColors" class="danger">{{
      msg("ui.settings.enterASixDigitHexColorWith")
    }}</small>
    <div class="bar palette-actions">
      <button @click="showColors = false">
        <X />{{ msg("ui.common.cancel") }}
      </button>
      <button class="primary" :disabled="!validColors" @click="apply">
        <Check />{{ msg("ui.settings.applyColors") }}
      </button>
    </div>
  </div>
  <h3 class="bar"><List />{{ msg("ui.settings.messageList") }}</h3>
  <SettingsGroup :label="msg('ui.settings.messageList')">
    <SettingsRow multiple :title="msg('ui.settings.density')" class="wrap">
      <SegmentGroup class="bar wrap density-options">
        <button
          v-for="(label, k) in {
            compact: msg('ui.settings.compact'),
            standard: msg('ui.settings.standard'),
            comfortable: msg('ui.settings.comfortable'),
          }"
          :aria-pressed="appearance.density === k"
          :class="{
            active: appearance.density === k,
            outline: appearance.density !== k,
          }"
          @click="look({ density: k })"
        >
          {{ label }}
        </button>
      </SegmentGroup></SettingsRow
    >
    <SettingsRow :title="msg('ui.settings.showAvatars')">
      <input
        role="switch"
        type="checkbox"
        :checked="!appearance.hide_avatars"
        @change="toggleAvatar"
      />
    </SettingsRow>
  </SettingsGroup>
  <h3 class="bar"><Languages />{{ msg("settings.language") }}</h3>
  <SettingsGroup :label="msg('settings.language')">
    <SettingsRow :title="msg('settings.interfaceLanguage')">
      <select
        :value="prefs.lang"
        :aria-label="msg('settings.interfaceLanguage')"
        data-interface-language
        @change="changeLanguage"
      >
        <option
          v-for="item in languages"
          :key="item.id"
          :lang="item.id"
          :value="item.value"
        >
          {{ item.name }}
        </option>
      </select>
    </SettingsRow>
  </SettingsGroup>
</template>
<style scoped>
.settings .color-edit input.hex {
  width: 86px;
  min-width: 0;
  font: 12px monospace;
}
.hex:invalid {
  outline: 1px solid var(--error);
}

.density-options {
  gap: 4px;
}
.settings .density-options button.active {
  background: var(--accent);
  color: var(--accentInk);
}

.settings .skins {
  gap: 12px;
}
.settings .skin {
  padding: 8px;
  gap: 9px;
  border-radius: 8px;
  background: var(--list);
  min-width: 0;
}
.settings .skin:not(.chosen):hover {
  border-color: var(--outline);
}
.settings .skin.chosen {
  border-color: var(--accent);
}
.mini-library {
  position: absolute;
  pointer-events: none;
}
.settings button.skin svg.mini-owl,
.settings .palette-editor svg.mini-owl {
  display: block;
  width: 100%;
  height: 76px;
  border: 1px solid var(--edge);
  border-radius: 5px;
  pointer-events: none;
}
.settings .palette-editor svg.mini-owl {
  width: min(100%, 350px);
  height: auto;
  align-self: center;
}
.mini-chips {
  display: flex;
  align-items: center;
  gap: 3px;
}
.mini-chips span {
  width: 12px;
  height: 12px;
  border: 1px solid var(--outline);
  border-radius: 50%;
}
.settings .palette-toggle {
  min-height: 34px;
  flex: none;
  gap: 7px;
  padding-inline: 12px;
  font-weight: 500;
}
.settings .palette-toggle svg {
  color: var(--accent);
  width: 17px;
  height: 17px;
}
@container (max-width:540px) {
  .mini-chips {
    display: none;
  }
}
.settings .palette-editor {
  gap: 14px;
}
.palette-editor .draft-colors {
  flex: 0 0 auto;
}
.settings .palette-title select {
  width: auto;
  max-width: 100%;
}
.palette-fields {
  display: grid;
  grid-template-columns: repeat(4, minmax(0, 1fr));
  gap: 10px;
}
.color-edit {
  padding: 6px 10px 10px;
  display: grid;
  grid-template-columns: auto minmax(0, 1fr);
  gap: 4px 8px;
  align-items: center;
  border: 1px solid var(--line);
  border-radius: 8px;
}
.color-edit.editing {
  border-color: var(--accent);
}
.color-edit button {
  grid-column: 1/-1;
  justify-content: space-between;
  padding: 2px 0;
}
.color-edit.editing button svg {
  color: var(--accent);
}
.settings .palette-fields input.hex {
  width: 100%;
  max-width: none;
}
.settings .palette-fields input[type="color"] {
  height: 32px;
  max-width: 34px;
  padding: 2px;
}
.palette-actions {
  justify-content: flex-end;
}
@container (max-width:730px) {
  .palette-fields {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }
}
@container (max-width:410px) {
  .palette-fields,
  .settings .skins {
    grid-template-columns: 1fr;
  }
}
</style>
