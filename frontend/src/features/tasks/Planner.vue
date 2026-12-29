<script setup lang="ts">
import { contextKey } from "../../shared/composables/keyboard";
import {
  viewKeys as scope,
  viewLabel,
} from "../../shared/composables/mailboxScope";
import SegmentGroup from "../../shared/ui/SegmentGroup.vue";
// 邮件和待办复用四象限，邮件按列分页，切换阅读保留视图。@author Andersen
import { focusRow } from "../workspace/rowFocus";
import StatusLabel from "../../shared/ui/StatusLabel.vue";
import { computed, ref, shallowRef, watch, onBeforeUnmount } from "vue";
import {
  ArrowLeft,
  Grid2x2,
  Plus,
  Mail,
  ListChecks,
  Pencil,
  Circle,
  CircleCheck,
  Workflow,
  ChevronLeft,
  ChevronRight,
  Ellipsis,
  Bell,
  Check,
} from "lucide-vue-next";
import {
  call,
  date,
  pulse,
  quadrants,
  warn,
  type MailSort,
  type Row,
  msg,
} from "../../bridge";
import { order, createTask, hints, type Task, type Priority } from "./planner";
const props = defineProps<{
  folder: string;
  query: string;
  sort: MailSort;
  version: number;
}>();
const emit = defineEmits<{
  back: [];
  rules: [];
  open: [Row];
  menu: [MouseEvent | KeyboardEvent, Row];
  edit: [Task];
  changed: [];
}>();
type Page = { rows: Row[]; total: number; offset: number };
type Tasks = {
  rows: { item: Task; filters: string[] }[];
  counts: Record<string, number>;
};
const tasks = shallowRef<Tasks>({ rows: [], counts: {} }),
  matrix = shallowRef<Record<string, Page>>({});
const taskMode = computed(() => props.folder === "Tasks"),
  single = ref(taskMode.value),
  filter = ref("Open");
const filters = computed(() => ({
  Open: msg("ui.tasks.open"),
  Today: msg("ui.tasks.today"),
  Soon: msg("ui.tasks.upcoming"),
  Late: msg("ui.tasks.overdue"),
  Done: msg("ui.tasks.done"),
  Review: msg("ui.tasks.review"),
}));
// 新建时保留仍匹配的当前筛选，避免在已完成、待确认等视图保存后看不到刚新建的任务。
function revealNew(due: number | null) {
  const now = Math.floor(Date.now() / 1000);
  const matches =
    due !== null &&
    ((filter.value === "Today" &&
      new Date(due * 1000).toDateString() ===
        new Date(now * 1000).toDateString()) ||
      (filter.value === "Soon" && due >= now && due <= now + 604800) ||
      (filter.value === "Late" && due < now));
  if (!matches) filter.value = "Open";
}
defineExpose({ revealNew });
// 邮箱范围改变时丢弃旧列表和各栏页码，防止新邮箱的第一页被跳过。
const emptyHint = computed(() => {
  if (filter.value === "Open" && !props.query.trim())
    return [
      msg("ui.tasks.noTasksYet"),
      msg("ui.tasks.createATaskOrAskTheAssistant"),
    ];
  if (filter.value === "Review")
    return [
      msg("ui.tasks.nothingToReview"),
      msg("ui.tasks.enableAutomaticTaskExtractionToReviewSuggestions"),
    ];
  return [msg("ui.tasks.noMatchingTasks"), msg("ui.tasks.tryAnotherFilter")];
});
const visible = computed(() =>
  tasks.value.rows
    .filter((v) => v.filters.includes(filter.value))
    .map((v) => v.item),
);
const groups = computed(() =>
  (single.value ? [null] : order).map((q: Priority | null) => {
    const key = q ?? "none",
      items = visible.value.filter((v) => !q || v.quadrant === q),
      page = matrix.value[key];
    return {
      q,
      key,
      items,
      name: q
        ? quadrants.value[q]
        : taskMode.value
          ? filters.value[filter.value as keyof typeof filters.value]
          : msg("ui.common.unassigned"),
      total: taskMode.value ? items.length : (page?.total ?? 0),
      offset: page?.offset ?? 0,
      rows: page?.rows ?? [],
    };
  }),
);
let token = 0,
  offsets: Record<string, number> = {};
async function load() {
  const current = ++token;
  if (taskMode.value) {
    const result = await call<Tasks>("tasks", {
      action: "board",
      query: props.query,
    });
    if (current === token) tasks.value = result;
  } else {
    const result = await call<Record<string, Page>>("list", {
      matrix: true,
      folder: props.folder,
      query: props.query,
      sort: props.sort,
      offsets,
    });
    if (current === token) {
      matrix.value = result;
      offsets = Object.fromEntries(
        Object.entries(result).map(([k, v]) => [k, v.offset]),
      );
    }
  }
}
watch(
  [
    () => props.folder,
    () => props.query,
    () => props.sort,
    scope,
    () => props.version,
    () => pulse.value.revision,
  ],
  (now, before, cleanup) => {
    const reset = now.slice(0, 4).some((v, i) => before[i] !== v);
    if (reset) {
      offsets = {};
      matrix.value = {};
      tasks.value = { rows: [], counts: {} };
    }
    token++;
    const timer = setTimeout(
      () => load().catch(warn),
      reset && props.query ? 140 : 0,
    );
    cleanup(() => clearTimeout(timer));
  },
  { immediate: true },
);
async function turn(key: string, n: number) {
  offsets[key] = n;
  await load();
}
// 仅打开当前范围中最后一次点击的原信，避免慢响应覆盖新视图。
let opening = 0;
function cancelOpen() {
  opening++;
}
onBeforeUnmount(cancelOpen);
watch([scope, filter, single, () => props.query], cancelOpen, {
  flush: "sync",
});
async function openSource(v: Task) {
  const n = ++opening;
  const row = await call<Row>("tasks", { action: "source", id: v.id });
  if (n === opening) emit("open", row);
}
function entryKey(event: KeyboardEvent) {
  const target = event.currentTarget as HTMLElement;
  focusRow(
    event,
    target.closest<HTMLElement>(".bucket") ?? undefined,
    ".entry-main",
  );
}
const pending = ref(new Set<string>());
async function toggle(v: Task) {
  if (!v.id || pending.value.has(v.id)) return;
  pending.value.add(v.id);
  try {
    await call("tasks", { action: v.suggested ? "accept" : "done", id: v.id });
    emit("changed");
  } finally {
    pending.value.delete(v.id);
  }
}
</script>
<template>
  <section class="planner page">
    <div class="tools bar wrap">
      <template v-if="taskMode">
        <h2 class="grow bar">
          {{ msg("ui.common.tasks")
          }}<small class="ellipsis" :title="viewLabel"
            >{{ msg("ui.tasks.mailFrom") }}{{ viewLabel }}</small
          >
        </h2>
        <SegmentGroup class="seg bar">
          <button
            :class="{ active: single }"
            :aria-pressed="single"
            @click="single = true"
          >
            <ListChecks />{{ msg("ui.tasks.list") }}</button
          ><button
            :class="{ active: !single }"
            :aria-pressed="!single"
            @click="single = false"
          >
            <Grid2x2 />{{ msg("ui.tasks.taskMatrix") }}
          </button>
        </SegmentGroup>
        <div class="grow" />
      </template>
      <template v-else>
        <button @click="emit('back')">
          <ArrowLeft />{{ msg("ui.tasks.backToMessages") }}
        </button>
        <h2 class="grow">
          {{
            folder === "Unread"
              ? msg("ui.common.unread")
              : msg("ui.common.inbox")
          }}
          · {{ msg("ui.common.matrix") }}
          <small class="ellipsis" :title="viewLabel">{{ viewLabel }}</small>
        </h2>
        <button class="outline" @click="single = !single">
          {{
            single
              ? msg("ui.common.backToMatrix")
              : msg("ui.tasks.viewUnassigned") + " " + (matrix.none?.total ?? 0)
          }}
        </button>
      </template>
      <button :title="msg('ui.common.automation')" @click="emit('rules')">
        <Workflow /><span v-if="!taskMode">{{
          msg("ui.common.automation")
        }}</span>
      </button>
      <button
        v-if="taskMode"
        class="primary"
        @click="emit('edit', createTask())"
      >
        <Plus />{{ msg("ui.common.newTask") }}
      </button>
    </div>
    <SegmentGroup class="bar wrap filters" v-if="taskMode">
      <button
        v-for="(name, key) in filters"
        :key="key"
        :aria-pressed="filter === key"
        :data-filter="key"
        :class="{ active: filter === key }"
        @click="filter = key"
      >
        {{ name }} <small>{{ tasks.counts[key] ?? 0 }}</small>
      </button>
    </SegmentGroup>
    <small class="guide" v-else
      >{{ msg("ui.tasks.rightClickToChangePriorityUseTo") }}
      {{
        folder === "Unread"
          ? msg("ui.tasks.readMessagesRetainPriorityInInbox")
          : ""
      }}</small
    >
    <div class="matrix" :class="{ single }">
      <section class="bucket" v-for="g in groups" :key="g.key" :data-q="g.q">
        <header v-if="!taskMode || !single" class="bar">
          <b class="code" v-if="g.q">{{ g.q }}</b><b :title="g.name">{{
            g.name
          }}</b
          ><small>{{ g.total }}</small>
          <div class="grow" />
          <small v-if="g.q" class="hint">{{ hints[g.q] }}</small>
          <button
            v-if="taskMode"
            :title="msg('ui.common.newTask')"
            @click="emit('edit', createTask(g.q ?? undefined))"
          >
            <Plus />
          </button>
          <template v-else-if="g.total > 50"
            ><button
              :disabled="!g.offset"
              @click="turn(g.key, g.offset - 50)"
              :title="msg('ui.tasks.previous')"
            >
              <ChevronLeft /></button
            ><small>{{ g.offset / 50 + 1 }}/{{ Math.ceil(g.total / 50) }}</small
            ><button
              :disabled="g.offset + 50 >= g.total"
              @click="turn(g.key, g.offset + 50)"
              :title="msg('ui.tasks.next')"
            >
              <ChevronRight /></button
          ></template>
        </header>
        <div class="scroll" :key="filter + '-' + g.offset + '-' + query">
          <div v-if="!g.total && taskMode && single" class="empty task-empty">
            <ListChecks />
            <h2>{{ emptyHint[0] }}</h2>
            <small>{{ emptyHint[1] }}</small>
          </div>
          <div v-else-if="!g.total" class="empty">
            {{ taskMode ? msg("ui.tasks.noTasks") : msg("ui.tasks.noMail") }}
          </div>
          <template v-if="taskMode">
            <div
              class="bar entry"
              v-for="v in g.items"
              :key="v.id"
              :data-q="v.quadrant"
            >
              <button
                v-if="!v.suggested"
                :disabled="pending.has(v.id!)"
                :title="
                  v.done ? msg('ui.tasks.reopen') : msg('ui.tasks.complete')
                "
                @click="toggle(v)"
              >
                <CircleCheck v-if="v.done" /><Circle v-else />
              </button>
              <button
                class="entry-main grow"
                @keydown="entryKey"
                :title="v.title"
                @click="emit('edit', v)"
              >
                <b class="ellipsis" :class="{ done: v.done }">{{ v.title }}</b>
                <small class="ellipsis">
                  <Bell
                    v-if="v.remind && v.due != null && !v.suggested && !v.done"
                  />
                  <StatusLabel
                    tone="error"
                    v-if="!v.done && v.due != null && v.due * 1000 < Date.now()"
                    class="danger"
                    >{{ msg("ui.tasks.overdue") }} ·
                  </StatusLabel>
                  {{ v.person ? v.person + " · " : ""
                  }}{{
                    v.due != null
                      ? date(v.due, true)
                      : msg("ui.tasks.noDeadline")
                  }}{{
                    v.source?.subject && v.source.subject !== v.title
                      ? " · " + v.source.subject
                      : ""
                  }}
                </small>
              </button>
              <small v-if="single" class="task-tag"
                ><i />{{ quadrants[v.quadrant] }}</small
              >
              <button
                v-if="v.suggested"
                :class="{ outline: single }"
                :disabled="pending.has(v.id!)"
                :title="msg('ui.tasks.acceptTask')"
                @click="toggle(v)"
              >
                <Check /><span v-if="single">{{ msg("ui.tasks.accept") }}</span>
              </button>
              <button
                v-if="v.source"
                :title="msg('ui.tasks.viewSource')"
                @click="openSource(v)"
              >
                <Mail />
              </button>
              <button :title="msg('ui.tasks.edit')" @click="emit('edit', v)">
                <Pencil />
              </button>
            </div>
          </template>
          <template v-else>
            <div
              class="bar entry"
              v-for="r in g.rows"
              :key="JSON.stringify([r.owner, r.id])"
              @contextmenu.prevent="emit('menu', $event, r)"
            >
              <button
                class="entry-main grow"
                @keydown="
                  contextKey($event)
                    ? emit('menu', $event, r)
                    : entryKey($event)
                "
                :title="r.title"
                @contextmenu.stop.prevent="emit('menu', $event, r)"
                aria-haspopup="menu"
                @click="emit('open', r)"
              >
                <b class="ellipsis" :class="{ priority: r.unread }">{{
                  r.title
                }}</b><small class="ellipsis"
                  >{{ r.sender }} · {{ date(r.time) }}
                  {{ r.restricted ? msg("ui.common.restricted") : "" }}</small
                >
              </button>
              <button
                :title="msg('ui.common.createTask')"
                @click="emit('edit', createTask(g.q ?? undefined, r))"
              >
                <Plus />
              </button>
              <button
                :title="msg('ui.tasks.moreMessageActions')"
                aria-haspopup="menu"
                @keydown.down.prevent.stop="emit('menu', $event, r)"
                @keydown.enter.prevent.stop="emit('menu', $event, r)"
                @click.stop="emit('menu', $event, r)"
              >
                <Ellipsis />
              </button>
            </div>
          </template>
        </div>
      </section>
    </div>
  </section>
</template>

<style scoped>
.matrix:not(.single) {
  overflow-y: auto;
  grid-template-rows: repeat(2, minmax(112px, 1fr));
}
.matrix.single {
  grid-template: minmax(0, 1fr) / minmax(0, 1fr);
}
.task-tag {
  display: inline-flex;
  flex: none;
  align-items: center;
  gap: 4px;
  margin: 0 6px;
  color: var(--sub);
}
.task-tag i {
  width: 7px;
  height: 7px;
  background: var(--q);
  border-radius: 50%;
}
.task-empty {
  display: flex;
  flex-direction: column;
  gap: 10px;
  align-items: center;
}
.task-empty svg {
  width: 36px;
  height: 36px;
  color: var(--dim);
}
.entry-main {
  min-width: 0;
}
.entry:focus-within {
  background: var(--wash);
  border-radius: 6px;
}
.entry-main b.done {
  color: var(--dim);
}
.entry[data-q] .entry-main b {
  font-size: 13.5px;
}
.bucket header small,
.planner .filters small {
  font-variant-numeric: tabular-nums;
}
.entry-main b {
  font-size: 13px;
  font-weight: 500;
}
.entry-main small {
  display: block;
  font-size: 11.5px;
  line-height: 17px;
}
.entry-main small svg {
  vertical-align: -2px;
  margin-right: 3px;
}
@container (max-width:410px) {
  .entry:has(.task-tag) {
    flex-wrap: wrap;
    padding: 4px 0;
  }
  .entry:has(.task-tag) .entry-main {
    flex-basis: calc(100% - 36px);
  }
  .task-tag {
    margin-right: auto;
  }
}
@container (max-width:300px) {
  .bucket header {
    gap: 3px;
    padding-inline: 5px;
  }
  .bucket header b:not(.code) {
    min-width: 0;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
}
.planner > .tools {
  padding-inline: 18px;
  min-height: 58px;
}
.planner h2 {
  font-size: 20px;
  letter-spacing: -0.02em;
}
.planner .filters {
  padding: 12px 18px;
  gap: 6px;
}
.planner .filters button {
  border-radius: 9px;
  min-height: 32px;
}
.planner .matrix {
  gap: 14px;
  padding: 14px 18px 18px;
}
.bucket {
  border-radius: 15px;
}
.bucket header {
  min-height: 48px;
  padding-inline: 12px;
  background: color-mix(in srgb, var(--q, var(--accent)) 7%, var(--list));
}
.bucket .code {
  background: var(--list);
  color: var(--q);
  border-radius: 7px;
  min-width: 28px;
  text-align: center;
  line-height: 21px;
}
.bucket header > small:not(.hint) {
  font-variant-numeric: tabular-nums;
  font-weight: 600;
}

.planner {
  container-type: inline-size;
}
@container (max-width:600px) {
  .planner > .tools {
    padding: 5px 9px;
    gap: 3px;
    min-height: 47px;
  }
  .planner > .tools h2 {
    flex: 0 0 auto;
    white-space: nowrap;
    font-size: 15px;
  }
  .planner > .tools button,
  .planner .filters button {
    padding-inline: 5px;
    gap: 3px;
  }
  .planner > .tools .seg button {
    padding-inline: 5px;
  }
  .planner .filters {
    padding: 6px 8px 0;
    gap: 2px;
  }
  .planner .matrix {
    padding: 8px;
    gap: 8px;
  }
  .bucket header {
    min-height: 38px;
    padding-inline: 6px;
  }
  .bucket header > b:not(.code) {
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
    min-width: 0;
  }
}
@container (max-width:410px) {
  .planner > .tools .seg button svg {
    display: none;
  }
  .planner > .tools h2 {
    flex: 1 0 auto;
  }
  .planner > .tools > .seg {
    order: 3;
  }
  .planner > .tools > div.grow {
    display: none;
  }
}
</style>
