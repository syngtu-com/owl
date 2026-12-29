<script setup lang="ts">
// 任务编辑只在确认时写入，取消保留原值。@author Andersen
import { plainKey } from "../../shared/composables/keyboard";
import { ref, onMounted } from "vue";
import { Mail, Check, Trash2, ListTodo } from "lucide-vue-next";
import DialogHeader from "../../shared/ui/DialogHeader.vue";
import { errorText, call, quadrants, msg } from "../../bridge";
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
      failure.value = msg("ui.tasks.checkTheDueDateAndTime");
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
    failure.value = errorText(e);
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
            ? msg("ui.common.newTask")
            : draft.suggested
              ? msg("ui.tasks.reviewTask")
              : msg("ui.tasks.editTask")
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
          >{{ msg("ui.tasks.title")
          }}<input
            class="grow"
            autofocus
            v-model.trim="draft.title"
            required
            maxlength="160"
            :placeholder="msg('ui.tasks.taskTitle')"
        /></label>
        <label
          >{{ msg("ui.tasks.person")
          }}<input
            class="grow"
            v-model.trim="draft.person"
            maxlength="64"
            :placeholder="msg('ui.tasks.person2')"
        /></label>
        <label
          >{{ msg("ui.tasks.due")
          }}<input type="datetime-local" class="grow" v-model="due"
        /></label>
        <div class="bar wrap quick">
          <button
            class="outline"
            type="button"
            v-for="(label, i) in [
              msg('ui.tasks.inOneHour'),
              msg('ui.tasks.today1800'),
              msg('ui.tasks.tomorrow1800'),
              msg('ui.tasks.clear'),
            ]"
            :key="i"
            :disabled="busy || (i === 3 && !due)"
            @click="quick((i + 1) % 4)"
          >
            {{ label }}
          </button>
        </div>
        <b id="task-priority">{{ msg("ui.tasks.priority") }}</b>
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
            msg("ui.tasks.remind")
          }}
          <small>{{
            msg("ui.tasks.setADueDateMissedRemindersAre")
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
              ? msg("ui.tasks.dismissSuggestion")
              : msg("ui.tasks.delete")
          }}
        </button>
        <div class="grow" />
        <button type="button" @click="emit('close')" :disabled="busy">
          {{ msg("ui.common.cancel") }}
        </button>
        <button class="primary" :disabled="busy || !draft.title.trim()">
          <Check />{{
            draft.id && !draft.suggested
              ? msg("ui.tasks.saveChanges")
              : msg("ui.tasks.addTask")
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
