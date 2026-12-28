<script setup lang="ts">
// 任务编辑只在确认时写入，取消保留原值。@author Andersen
import { plainKey } from "../../shared/composables/keyboard";
import { ref, onMounted } from "vue";
import { Mail, Check, Trash2, ListTodo } from "lucide-vue-next";
import DialogHeader from "../../shared/ui/DialogHeader.vue";
import { call, t, quadrants } from "../../bridge";
import { type Task, order, hints } from "./planner";
import { localTime, quickDeadline, readDeadline } from "./deadline";
const props = defineProps<{ item: Task }>();
const emit = defineEmits<{ close: []; saved: [due: number | null] }>();
const box = ref<HTMLDialogElement>(),
  draft = ref({ ...props.item }),
  busy = ref(false),
  failure = ref("");
const due = ref(props.item.due != null ? localTime(props.item.due) : "");
onMounted(() => box.value?.showModal());
// 快捷选择也保留具体时间点，回拨当天的两个 01:30 可以正确区分。
function quick(mode: number) {
  const value = quickDeadline(mode);
  draft.value.due = value;
  due.value = value == null ? "" : localTime(value);
}
// 键盘按四象限的实际行列移动，焦点和选中分开，回车或空格才确认选择。
function movePriority(event: KeyboardEvent) {
  if (!plainKey(event)) return;
  const grid = event.currentTarget as HTMLElement;
  const items = Array.from(
    grid.querySelectorAll<HTMLButtonElement>("button[data-q]"),
  );
  const i = items.indexOf(event.target as HTMLButtonElement);
  if (i < 0) return;
  const next: Record<string, number> = {
    ArrowLeft: i - (i % 2),
    ArrowRight: i - (i % 2) + 1,
    ArrowUp: i % 2,
    ArrowDown: (i % 2) + 2,
    Home: 0,
    End: items.length - 1,
  };
  const button = items[next[event.key]];
  if (!button) return;
  event.preventDefault();
  button.focus();
}
async function save(remove = false) {
  if (busy.value) return;
  busy.value = true;
  try {
    const v = draft.value;
    const seconds = remove ? v.due : readDeadline(due.value, v.due);
    if (seconds === undefined) {
      failure.value = t("请检查截止时间", "Check the due date and time");
      return;
    }
    await call("tasks", {
      action: remove ? "delete" : v.id ? "edit" : "new",
      id: v.id,
      title: v.title,
      person: v.person,
      due: seconds,
      remind: v.remind,
      quadrant: v.quadrant,
      mail: v.source && { owner: v.source.owner, id: v.source.id },
    });
    emit("saved", seconds);
  } catch (e) {
    failure.value = String(e);
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <dialog
    class="task-dialog"
    aria-labelledby="task-dialog-title"
    :aria-busy="busy"
    ref="box"
    @cancel.prevent="!busy && emit('close')"
    @keydown.stop
  >
    <form class="stack" @submit.prevent="save()">
      <DialogHeader
        title-id="task-dialog-title"
        :icon="ListTodo"
        :busy="busy"
        @close="emit('close')"
      >
        {{
          !draft.id
            ? t("新建待办", "New task")
            : draft.suggested
              ? t("确认待办", "Review task")
              : t("编辑待办", "Edit task")
        }}
      </DialogHeader>
      <div class="task-fields dialog-body scroll stack">
        <div v-if="draft.source" class="bar">
          <Mail aria-hidden="true" /><small
            class="ellipsis"
            :title="draft.source.subject"
            >{{ draft.source.subject }}</small
          >
        </div>
        <label
          >{{ t("待办标题", "Title")
          }}<input
            class="grow"
            autofocus
            v-model.trim="draft.title"
            required
            maxlength="160"
            :placeholder="t('待办标题', 'Task title')"
        /></label>
        <label
          >{{ t("负责人", "Person")
          }}<input
            class="grow"
            v-model.trim="draft.person"
            maxlength="64"
            :placeholder="t('相关人员', 'Person')"
        /></label>
        <label
          >{{ t("截止时间", "Due")
          }}<input type="datetime-local" class="grow" v-model="due"
        /></label>
        <div class="bar wrap quick">
          <button
            class="outline"
            type="button"
            v-for="(label, i) in [
              t('1 小时后', 'In one hour'),
              t('今天 18:00', 'Today 18:00'),
              t('明天 18:00', 'Tomorrow 18:00'),
              t('不设置', 'Clear'),
            ]"
            :key="i"
            :disabled="busy || (i === 3 && !due)"
            @click="quick((i + 1) % 4)"
          >
            {{ label }}
          </button>
        </div>
        <b id="task-priority">{{ t("时间管理四象限", "Priority") }}</b>
        <div
          class="priority-grid"
          @keydown="movePriority"
          role="group"
          aria-labelledby="task-priority"
        >
          <button
            type="button"
            v-for="q in order"
            :key="q"
            :data-q="q"
            :disabled="busy"
            :aria-pressed="draft.quadrant === q"
            @click="draft.quadrant = q"
          >
            <b>{{ q }}</b><span class="grow"
              >{{ quadrants[q] }}<small>{{ hints[q] }}</small></span
            ><Check v-if="draft.quadrant === q" />
          </button>
        </div>
        <label class="reminder"
          ><input type="checkbox" v-model="draft.remind" />{{
            t("到期提醒", "Remind")
          }}
          <small>{{
            t(
              "需设置截止时间。退出期间错过的提醒会在下次启动时补发。",
              "Set a due date. Missed reminders are checked the next time Owl opens.",
            )
          }}</small></label
        >
      </div>
      <div v-if="failure" role="alert" class="danger">{{ failure }}</div>
      <div class="bar task-actions wrap">
        <button
          type="button"
          class="danger"
          v-if="draft.id"
          :disabled="busy"
          @click="save(true)"
        >
          <Trash2 />{{
            draft.suggested
              ? t("忽略建议", "Dismiss suggestion")
              : t("删除", "Delete")
          }}
        </button>
        <div class="grow" />
        <button type="button" @click="emit('close')" :disabled="busy">
          {{ t("取消", "Cancel") }}
        </button>
        <button class="primary" :disabled="busy || !draft.title.trim()">
          <Check />{{
            draft.id && !draft.suggested
              ? t("保存更改", "Save changes")
              : t("添加待办", "Add task")
          }}
        </button>
      </div>
    </form>
  </dialog>
</template>

<style scoped>
.task-dialog {
  width: min(568px, 95vw);
}
.task-dialog form {
  min-height: 0;
  gap: 0;
}
.task-actions,
.task-dialog [role="alert"] {
  padding: var(--space-md) var(--dialog-inset);
}
.task-dialog [role="alert"] {
  max-height: 20vh;
  overflow: auto;
  overflow-wrap: anywhere;
  user-select: text;
}
.task-dialog .task-fields {
  --task-label: 5em;
  --field-gap: 10px;
  gap: var(--field-gap);
}
.task-fields > * {
  flex-shrink: 0;
}
.task-actions {
  border-top: 1px solid var(--line);
  background: var(--list);
  color: var(--listInk);
  gap: var(--space-sm);
}
.task-actions button {
  min-height: var(--control-height);
  padding-inline: var(--space-md);
}
.task-dialog .task-fields > label:not(.reminder) {
  display: grid;
  grid-template-columns: var(--task-label) minmax(0, 1fr);
  gap: var(--field-gap);
  align-items: center;
}
.task-dialog .task-fields > label input.grow {
  width: 100%;
  min-width: 0;
  min-height: var(--control-height);
}
.quick {
  margin-inline-start: calc(var(--task-label) + var(--field-gap));
  gap: 4px;
}
.quick button {
  min-height: 28px;
  padding: 3px 7px;
}
.task-dialog .reminder {
  gap: 7px;
  display: flex;
  align-items: center;
  white-space: nowrap;
  border-top: 1px solid var(--line);
  padding-top: 10px;
}
.reminder small {
  white-space: normal;
}
.task-dialog .priority-grid button {
  white-space: normal;
}
.task-dialog .priority-grid button span {
  min-width: 0;
  overflow-wrap: anywhere;
}
@media (max-width: 480px) {
  .task-dialog .task-fields > label:not(.reminder) {
    grid-template-columns: minmax(0, 1fr);
    gap: var(--space-xs);
  }
  .task-dialog .priority-grid {
    gap: 6px;
  }
  .task-dialog .priority-grid button {
    padding: 6px;
  }
  .quick {
    margin-inline-start: 0;
  }
}
</style>
