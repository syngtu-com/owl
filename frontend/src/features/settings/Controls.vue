<script setup lang="ts">
import { globalAccountsLabel } from "../../shared/composables/mailboxScope";
// 用量、权限和模型数据保护均使用宿主的真实策略与审计记录。@author Andersen
import ActionMenu from "../../shared/ui/ActionMenu.vue";
import StatusLabel from "../../shared/ui/StatusLabel.vue";
import TokenAmount from "../../shared/ui/TokenAmount.vue";
import ProviderMark from "../../shared/icons/ProviderMark.vue";
import { computed, ref, watch } from "vue";
import {
  RefreshCw,
  ChartNoAxesColumn,
  ListChecks,
  EyeOff,
  History,
  SlidersHorizontal,
  ScrollText,
  Info,
  Mail,
  Paperclip,
  ListTodo,
  Sparkles,
  ChevronDown,
  RotateCcw,
  Save,
  ShieldCheck,
  LockKeyhole,
  Check,
  Trash2,
} from "lucide-vue-next";
import { t, initial, call } from "../../bridge";
type Choice = { id: string; name: string };
type Privacy = {
  blocked: boolean;
  local: boolean;
  mask_email: boolean;
  mask_phone: boolean;
  hidden: string[];
  targets: string[] | null;
};
type Access = {
  inherited: boolean;
  models: Choice[];
  simulation?: {
    actions: string[];
    index: number;
    decision: string;
    reasons: string[];
    hidden: string[];
    model: boolean;
    send: boolean;
  };
  sources: Choice[];
  targets: (Choice & {
    active: boolean;
    host?: string;
    allowed: boolean;
    localAllowed: boolean;
  })[];
  globalHidden?: string[];
  configured?: number;
  fields: Choice[];
  presets: { name: string; active: boolean }[];
  days: number;
  logBytes?: number;
  privacy: Privacy;
  demand: boolean;
  rows: {
    group: string;
    id: string;
    label: string;
    detail: string;
    fixed: boolean;
    decision: string;
    limit: string | null;
    effective: string;
  }[];
};
// 连接标识只用于当前限额选择，已删除密钥只保留历史计数。
type UsageRow = {
  name: string;
  provider: string;
  active?: boolean;
  totals?: {
    calls: number;
    errors: number;
    missing: number;
    input: number;
    output: number;
  } | null;
};
type Usage = {
  keys: (UsageRow & { id: string; model: string })[];
  others: UsageRow[];
  legacy: UsageRow[];
  total: number;
  used: number[];
  budget: { warning: number; overflow: string; limits: number[] };
};
type Entry = {
  time: number;
  name: string;
  task: string;
  model: string;
  ms: number;
  failed: boolean;
  input: number | null;
  output: number | null;
  action: string;
  result: string;
};
const props = defineProps<{ view: string }>();
const access = ref<Access>(),
  usage = ref<Usage>(),
  entries = ref<Entry[]>([]),
  operation = ref(0),
  owner = ref(
    props.view === "check"
      ? (initial.value?.accounts[initial.value.active]?.key ??
          initial.value?.accounts[0]?.key ??
          "")
      : "",
  ),
  source = ref(""),
  key = ref(""),
  busy = ref(false),
  message = ref(""),
  limit = ref(50);
const control = computed(
  () => !["usage", "calls", "audit"].includes(props.view),
);
const scoped = computed(() => !!(owner.value || source.value));
const emit = defineEmits<{ dirty: [boolean] }>();
const groups: Record<string, typeof Mail> = {
  服务商联动: RefreshCw,
  邮件管理: Mail,
  附件管理: Paperclip,
  待办事项: ListTodo,
  模型调用: Sparkles,
};
const closed = ref(new Set<string>());
const editing = computed(() => ["permissions", "data"].includes(props.view));
// 模型出口独立放在数据访问。仅暂存本页改动，保留原判定以检测覆盖冲突。
const rows = computed(() =>
  (access.value?.rows ?? []).filter(
    (row) =>
      props.view === "check" ||
      (row.group === "模型调用") === (props.view === "data"),
  ),
);
const sections = computed(() =>
  Array.from(new Set(rows.value.map((r) => r.group))).map((group) => ({
    group,
    items: rows.value.filter((row) => row.group === group),
  })),
);
// 页面只预览当前草稿。连接地址和全局限制均以宿主的同一套判断为准。
const privacyPreview = computed(() => {
  const a = access.value;
  if (!a || props.view !== "privacy") return;
  const p = a.privacy;
  const target = a.targets.find((v) => v.active);
  const hidden = a.fields
    .filter((v) => p.hidden.includes(v.id) || a.globalHidden?.includes(v.id))
    .map((v) => v.name);
  const allowed =
    !!target &&
    !p.blocked &&
    (p.local ? target.localAllowed : target.allowed) &&
    (p.targets === null || p.targets.includes(target.id));
  return {
    hidden: hidden.join("、") || t("无", "None"),
    target: target?.name,
    allowed,
  };
});
const customCount = computed(
  () => rows.value.filter((r) => !r.fixed && draftLevel(r) != null).length,
);
const changes = ref<Record<string, string | null>>({});
const limits = ref<string[]>([]);
const storedBudget = ref("");
const changedBudget = computed(
  () =>
    !!usage.value &&
    (JSON.stringify(usage.value.budget) !== storedBudget.value ||
      limits.value.some(
        (s, i) => s !== displayLimit(usage.value!.budget.limits[i]),
      )),
);
// 分开保留两个快照，保存隐私开关时不覆盖未提交的保留天数。
// Rust 将隐藏字段与允许目标作为集合处理。取消勾选后再选回不应产生未保存提示。
function privacyState(v: Privacy) {
  return JSON.stringify({
    ...v,
    hidden: [...v.hidden].sort(),
    targets: v.targets && [...v.targets].sort(),
  });
}
const savedPrivacy = ref(""),
  savedDays = ref(0);
const privacyDirty = computed(
  () =>
    props.view === "privacy" &&
    !!access.value &&
    privacyState(access.value.privacy) !== savedPrivacy.value,
);
const daysDirty = computed(
  () => !!access.value && access.value.days !== savedDays.value,
);
function undoPrivacy() {
  if (access.value) access.value.privacy = JSON.parse(savedPrivacy.value);
  message.value = "";
}
const dirty = computed(
  () =>
    changedBudget.value ||
    privacyDirty.value ||
    daysDirty.value ||
    Object.keys(changes.value).length > 0,
);
// 0 显示为不限。保留非法输入，避免非数字被浏览器转换为空后意外放开限制。
const displayLimit = (n: number) => (n === 0 ? "" : String(n));
function undoBudget() {
  if (!usage.value) return;
  usage.value.budget = JSON.parse(storedBudget.value);
  limits.value = usage.value.budget.limits.map(displayLimit);
  message.value = "";
}
async function switchKey(event: Event) {
  const select = event.target as HTMLSelectElement,
    next = select.value;
  select.value = key.value;
  if (changedBudget.value) await call("discardRules");
  key.value = next;
}
function saveBudget() {
  if (!usage.value || !validBudget.value || !changedBudget.value) return;
  return update("budget", {
    ...usage.value.budget,
    limits: limits.value.map((n) => Number(n)),
  });
}
function nearLimit(i: number) {
  const max = Number(limits.value[i]),
    u = usage.value;
  return !!u && max > 0 && u.used[i] * 100 >= max * u.budget.warning;
}
const usageGroups = computed(() =>
  !usage.value
    ? []
    : [
        { title: "", values: usage.value.keys },
        {
          title: t(
            "已删除、已替换或未保存的密钥",
            "Deleted, replaced or unsaved keys",
          ),
          values: usage.value.others ?? [],
        },
        {
          title: t("历史用量", "Historical usage"),
          values: usage.value.legacy ?? [],
          legacy: true,
        },
      ],
);
watch(dirty, (v) => emit("dirty", v), { flush: "sync" });
function prior(r: Access["rows"][number]) {
  return scoped.value ? r.limit : r.decision;
}
function choose(r: Access["rows"][number], value: string | null) {
  if (r.fixed) return;
  if (prior(r) === value) delete changes.value[r.id];
  else changes.value[r.id] = value;
}
function submitDecisions() {
  const value = rows.value
    .filter((r) => Object.hasOwn(changes.value, r.id))
    .map((r) => ({ id: r.id, before: prior(r), next: changes.value[r.id] }));
  return update("decisions", value);
}
const decisions = computed(() => ({
  allow: t("允许", "Allow"),
  ask: t("每次询问", "Ask every time"),
  deny: t("禁止", "Deny"),
}));
// 仅展示当前编辑层与全局的交集，正式执行继续由 Rust 合并各层并核验。
type AccessRow = Access["rows"][number];
function draftLevel(r: AccessRow) {
  return Object.hasOwn(changes.value, r.id) ? changes.value[r.id] : prior(r);
}
function level(r: AccessRow) {
  if (props.view === "check") return r.effective;
  const local = draftLevel(r) ?? r.decision;
  return scoped.value && (r.decision === "deny" || local === "allow")
    ? r.decision
    : local;
}
function scopedLabel(r: AccessRow) {
  const value = draftLevel(r);
  return !value
    ? t("继承全局", "Inherited")
    : level(r) !== value
      ? t("全局限制", "Globally restricted")
      : t("单独设置", "Custom");
}
function count(items: AccessRow[], mode: string) {
  return items.filter((r) => !r.fixed && level(r) === mode).length;
}
const presetHint = computed(() => {
  const id = dirty.value
    ? -1
    : (access.value?.presets.findIndex((p) => p.active) ?? -1);
  return (
    [
      t(
        "所有可选权限均已关闭。手动收发、管理邮件不受影响。",
        "All optional permissions are off. Manual mail actions remain available.",
      ),
      t(
        "仅允许读取邮件。请在「数据访问」中单独选择可以提供给模型的内容。",
        "Read only. Choose the data available to models separately under Access.",
      ),
      t(
        "允许读取和起草，整理邮件、处理附件和创建提醒前会询问你。",
        "Read and draft. Ask before organizing, handling files or creating reminders.",
      ),
      t(
        "自动执行已开放的本机操作。发送仍需核对，数据访问需单独授权。",
        "Automate permitted local actions. Sending requires review and model access needs separate permission.",
      ),
    ][id] ??
    t(
      "已自定义操作权限。切换方案会替换下方选项，「全部关闭」也会撤销模型数据访问。",
      "Custom permissions. Switching presets replaces these choices. Turning everything off also revokes model access.",
    )
  );
});
let token = 0;
async function load() {
  const seq = ++token;
  const page = control.value ? "control" : props.view;
  access.value = undefined;
  usage.value = undefined;
  message.value = "";
  const p = {
    page,
    simulate: props.view === "check",
    retention: props.view === "retention",
    index: operation.value,
    key: key.value,
    owner: owner.value,
    source: source.value || undefined,
  };
  const v = await call<Access | Usage | Entry[]>("config", p);
  if (seq !== token) return;
  if (page === "control") {
    const item = v as Access;
    savedPrivacy.value = privacyState(item.privacy);
    savedDays.value = item.days;
    access.value = item;
  } else if (page === "usage") {
    const summary = v as Usage;
    storedBudget.value = JSON.stringify(summary.budget);
    limits.value = summary.budget.limits.map(displayLimit);
    usage.value = summary;
  } else entries.value = v as Entry[];
}
watch(source, () => {
  operation.value = 0;
});
watch([key, source, owner, operation], load, { immediate: true });
// 空白限额沿用 v1 的不限语义。天数、百分比必须为有效整数。
const validDays = computed(
  () =>
    !!access.value &&
    Number.isInteger(access.value.days) &&
    access.value.days >= 0 &&
    access.value.days <= 3650,
);
const validBudget = computed(() => {
  const b = usage.value?.budget;
  return (
    !!b &&
    Number.isInteger(b.warning) &&
    b.warning >= 1 &&
    b.warning <= 100 &&
    limits.value.length === 4 &&
    limits.value.every((n) => /^[0-9]{0,12}$/.test(n))
  );
});
// 只有宿主确认保存后才切换开关，取消授权时保留其他未提交的编辑。
function toggleDemand(event: Event) {
  const box = event.target as HTMLInputElement;
  const next = box.checked;
  box.checked = !!access.value?.demand;
  return update("demand", next);
}
async function update(action: string, value: unknown, extra: object = {}) {
  if (busy.value) return;
  busy.value = true;
  try {
    await call("settings", {
      action,
      value,
      key: key.value,
      owner: owner.value,
      source: source.value || undefined,
      ...extra,
    });

    // 立即生效的独立开关和天数不能清掉尚未提交的字段编辑。
    if (action === "demand" && access.value)
      access.value.demand = Boolean(value);
    else if (action === "decisions") {
      changes.value = {};
      await load();
    } else if (action !== "retention" && action !== "privacy") await load();
    else if (action === "privacy" && access.value) {
      if (owner.value) access.value.inherited = false;
      savedPrivacy.value = privacyState(access.value.privacy);
    } else if (action === "retention") {
      // 保存会立即清理旧记录，必须用写入后的数据重新估算占用。
      await load();
    }
    message.value =
      action === "clearFinishedLogs"
        ? t("已清理结束记录", "Finished records cleared")
        : t("设置已保存", "Saved");
  } catch (e) {
    if (
      action !== "decisions" &&
      action !== "demand" &&
      action !== "budget" &&
      action !== "privacy" &&
      action !== "retention"
    )
      await load();
    throw e;
  } finally {
    busy.value = false;
  }
}
</script>
<template>
  <fieldset class="stack control" :disabled="busy">
    <template v-if="access">
      <div v-if="view !== 'retention'" class="bar wrap panel scope-picker">
        <SlidersHorizontal />
        <label class="grow"
          >{{ t("权限范围", "Scope")
          }}<select
            v-model="owner"
            :disabled="dirty || (!!source && view !== 'check')"
          >
            <option value="" v-if="view !== 'check'">
              {{ globalAccountsLabel() }}
            </option>
            <option
              v-for="a in initial?.accounts"
              :value="a.key"
              :data-mailbox="a.key"
            >
              {{ a.email }}
            </option>
          </select></label
        >
        <select
          v-if="view !== 'privacy'"
          v-model="source"
          :aria-label="t('来源', 'Source')"
          :disabled="dirty || (!!owner && view !== 'check')"
        >
          <option value="">
            {{
              view === "check"
                ? t("助手对话", "Assistant")
                : t("全部来源", "All sources")
            }}
          </option>
          <option v-for="s in access.sources" :value="s.id">
            {{ s.name }}
          </option>
        </select>
      </div>
      <template v-if="view === 'check'">
        <div v-if="access.simulation" class="panel stack simulation">
          <label
            >{{ t("模拟执行", "Simulate action")
            }}<select v-model.number="operation">
              <option v-for="(name, i) in access.simulation.actions" :value="i">
                {{ name }}
              </option>
            </select></label
          >
          <label v-if="access.simulation.model"
            >{{ t("模型", "Model")
            }}<select v-model="key">
              <option value="">
                {{ t("当前启用项", "Active connection") }}
              </option>
              <option v-for="m in access.models" :value="m.id">
                {{ m.name }}
              </option>
            </select></label
          >
          <b class="bar expected"
            ><ListChecks />{{ t("预计结果", "Expected outcome") }} ·
            {{ access.simulation.decision }}</b
          >
          <small v-for="reason in access.simulation.reasons">{{
            reason
          }}</small>
          <small
            v-if="access.simulation.model && access.simulation.hidden.length"
            >{{ t("隐藏或遮盖", "Hidden or masked") }} ·
            {{ access.simulation.hidden.join("、") }}</small
          >
          <small v-if="access.simulation.send">{{
            t(
              "必须由你在写信窗口核对并发送。",
              "Only you can review and send in Compose.",
            )
          }}</small>
          <small>{{
            t(
              "模拟不会读取邮件、切换密钥或调用模型。",
              "Simulation reads no mail, changes no keys and makes no model calls.",
            )
          }}</small>
        </div>
        <small v-else>{{ t("请先添加邮箱。", "Add an account first.") }}</small>
      </template>
      <template v-if="editing || view === 'check'">
        <small v-if="editing && scoped" data-scope-count>{{
          customCount
            ? customCount + t(" 项单独设置", " custom settings")
            : t("全部继承全局", "All inherited")
        }}</small>
        <small v-else-if="editing && access.configured != null"
          >{{ access.configured
          }}{{ t(" 个邮箱单独设置", " accounts with overrides") }}</small
        >
        <section
          class="panel stack policy-presets"
          v-if="!scoped && view === 'permissions'"
        >
          <h3 class="bar">
            <ShieldCheck />{{ t("权限方案", "Permission preset") }}
          </h3>
          <div class="bar wrap">
            <button
              v-for="(v, i) in access.presets"
              :disabled="dirty"
              :class="{ active: !dirty && v.active }"
              :aria-pressed="!dirty && v.active"
              @click="update('preset', null, { index: i })"
            >
              {{ v.name }}
            </button>
          </div>
          <small>{{ presetHint }}</small>
        </section>
        <small>{{
          view === "check"
            ? t(
                "下列结果合并全局、邮箱和来源限制，实际执行仍需通过安全和预算检查。",
                "Effective permissions before security and budget checks.",
              )
            : t(
                "邮箱和来源限制只会收紧全局权限。",
                "Scoped decisions can only restrict global access.",
              )
        }}</small>
        <div
          class="panel rows permission-card"
          v-for="{ group, items } in sections"
          :key="group"
        >
          <button
            class="permission-title"
            :aria-expanded="!closed.has(group)"
            @click="
              closed.has(group) ? closed.delete(group) : closed.add(group)
            "
          >
            <component :is="groups[group] ?? ShieldCheck" /><b class="grow">{{
              group === "模型调用"
                ? t("提供给模型的数据", "Model access")
                : group
            }}</b>
            <small class="decision-counts">
              <span v-for="(caption, id) in decisions" :key="id">
                <i :data-level="id" />{{ caption }} {{ count(items, id) }}
              </span></small
            ><ChevronDown />
          </button>
          <div
            v-for="r in items"
            :key="r.id"
            v-show="!closed.has(group)"
            class="bar"
          >
            <LockKeyhole v-if="r.fixed" :aria-label="t('固定权限', 'Locked')" />
            <div class="grow">
              <b>{{ r.label }}</b><small>{{ r.detail }}</small>
            </div>
            <small v-if="editing && scoped && !r.fixed">{{
              scopedLabel(r)
            }}</small>
            <b v-if="view === 'check'" :data-level="r.effective">{{
              decisions[r.effective as keyof typeof decisions]
            }}</b>
            <select
              v-else
              :aria-label="r.label"
              :disabled="r.fixed"
              :data-level="level(r)"
              :value="(r.fixed ? r.decision : draftLevel(r)) ?? ''"
              @change="
                choose(r, ($event.target as HTMLSelectElement).value || null)
              "
            >
              <option
                v-if="scoped && !r.fixed"
                value=""
                :data-level="r.decision"
              >
                {{ t("继承", "Inherit") }} ·
                {{ decisions[r.decision as keyof typeof decisions] }}
              </option>
              <template v-for="(name, id) in decisions" :key="id">
                <option
                  v-if="!scoped || id !== 'allow' || draftLevel(r) === 'allow'"
                  :data-level="id"
                  :value="id"
                >
                  {{ name }}
                </option>
              </template>
            </select>
          </div>
        </div>
        <div v-if="editing" class="bar wrap decision-actions">
          <small class="grow">{{
            dirty
              ? t("有未保存的更改", "Unsaved changes")
              : t("所有模型共用", "Shared by all models")
          }}</small>
          <button
            v-if="scoped && customCount"
            @click="rows.forEach((r) => choose(r, null))"
          >
            <RotateCcw />{{ t("全部继承", "Inherit all") }}
          </button>
          <button v-if="dirty" data-discard-decisions @click="changes = {}">
            <RotateCcw />{{ t("撤销更改", "Discard changes") }}
          </button>
          <button
            class="primary"
            data-save-decisions
            :disabled="!dirty"
            @click="submitDecisions"
          >
            <Save />{{ t("保存设置", "Save settings") }}
          </button>
        </div>
      </template>
      <template v-if="view === 'data' && !scoped">
        <label class="panel demand-row"
          >{{ t("按需读取邮件", "Read mail on demand")
          }}<input
            type="checkbox"
            role="switch"
            :checked="access.demand"
            @change="toggleDemand"
            :disabled="dirty"
        /></label>
        <small>{{
          t(
            "提供内容还需要「操作权限」中的读取邮件权限。附件、授权码和 API Key 不作为邮件内容提供给模型。",
            "Mail access is also required. Attachments, app passwords and API keys are excluded.",
          )
        }}</small>
      </template>
      <template v-if="view === 'privacy'">
        <div class="bar" v-if="owner">
          <small class="grow">{{
            access.inherited
              ? t("继承全局", "Inheriting global policy")
              : t("与全局取更严格的限制", "The stricter policy applies")
          }}</small>
          <button
            v-if="!access.inherited"
            class="outline"
            :disabled="dirty"
            @click="update('inheritPrivacy', null)"
          >
            {{ t("恢复继承", "Reset to inherited") }}
          </button>
        </div>
        <div class="panel rows">
          <h3 class="bar"><Sparkles />{{ t("模型范围", "Model scope") }}</h3>
          <label
            v-for="(name, k) in {
              blocked: t('禁止提供邮件', 'Block mail sharing'),
              local: t('仅限本地模型', 'Local models only'),
            }"
            >{{ name
            }}<input type="checkbox" role="switch" v-model="access.privacy[k]"
          /></label>
          <label
            >{{ t("限定可用模型", "Restrict models")
            }}<input
              type="checkbox"
              :checked="access.privacy.targets !== null"
              @change="
                access.privacy.targets =
                  access.privacy.targets === null ? [] : null
              "
          /></label>
          <small v-if="access.privacy.local">{{
            t(
              "仅允许 localhost、127.0.0.1 和 [::1]。请确认本机服务不会转发数据。",
              "Only localhost, 127.0.0.1 and [::1]. Check your local service does not forward data.",
            )
          }}</small>
          <template v-if="access.privacy.targets">
            <small>{{
              t(
                "同时绑定配置、服务商、接口地址和模型。变更后需重新选择。",
                "Changing the connection, provider, endpoint or model requires re-selection.",
              )
            }}</small>
            <small
              v-if="
                !access.targets.some((m) =>
                  access?.privacy.targets?.includes(m.id),
                )
              "
              class="threshold"
              >{{
                t(
                  "未选中有效配置时禁止提供邮件。",
                  "Mail sharing is blocked until a valid connection is selected.",
                )
              }}</small
            >
            <label
              class="privacy-target"
              v-for="m in access.targets"
              :key="m.id"
              ><span
                >{{ m.name }}<small v-if="m.host">{{ m.host }}</small></span
              ><input
                type="checkbox"
                v-model="access.privacy.targets"
                :value="m.id" /></label
          ></template>
        </div>
        <section class="panel stack privacy-fields">
          <h3 class="bar">
            <EyeOff />{{ t("隐藏邮件字段", "Hidden mail fields") }}
          </h3>
          <small>{{
            t(
              "选中即隐藏。只会裁剪当前操作本来就能读取的字段。",
              "Selected fields are removed before model requests.",
            )
          }}</small>
          <div class="bar wrap">
            <button
              class="outline"
              v-for="v in access.fields"
              :key="v.id"
              :data-hide-field="v.id"
              :aria-pressed="access.privacy.hidden.includes(v.id)"
              :class="{ primary: access.privacy.hidden.includes(v.id) }"
              @click="
                access.privacy.hidden = access.privacy.hidden.includes(v.id)
                  ? access.privacy.hidden.filter((id) => id !== v.id)
                  : [...access.privacy.hidden, v.id]
              "
            >
              <Check v-if="access.privacy.hidden.includes(v.id)" />{{ v.name }}
            </button>
          </div>
          <small v-if="privacyPreview" data-privacy-preview role="status"
            >{{ t("当前隐藏 ", "Hidden ") }}{{ privacyPreview.hidden }} ·
            <template v-if="privacyPreview.target"
              >{{ privacyPreview.target }} ·
              {{
                privacyPreview.allowed
                  ? t("符合模型范围", "Within model scope")
                  : t("已限制", "Restricted")
              }}</template
            >
            <template v-else>{{
              t("尚未启用模型", "No active model")
            }}</template>
          </small>
        </section>
        <div class="panel rows">
          <h3 class="bar">
            <LockKeyhole />{{ t("本机脱敏", "Local redaction") }}
          </h3>
          <small>{{
            t(
              "默认遮盖常见验证码、重置链接、密钥、身份证号和银行卡号。",
              "Common verification codes, reset links, keys, identity and card numbers are masked by default.",
            )
          }}</small>
          <label
            v-for="(name, k) in {
              mask_phone: t('遮盖电话号码', 'Mask phone numbers'),
              mask_email: t('遮盖邮箱地址', 'Mask addresses'),
            }"
          >
            {{ name
            }}<input
              type="checkbox"
              role="switch"
              v-model="access.privacy[k]"
            />
          </label>
        </div>
        <small class="bar budget-note"
          ><Info />{{
            t(
              "适用于对话、按需读信、收件规则和报告。签名、引用和敏感信息按格式识别，可能误判或遗漏。仅限制邮件数据时仍可进行纯文字对话。",
              "Applies to chats, on-demand reading, rules and reports. Detection may miss sensitive text. Blocking mail does not block text-only chats.",
            )
          }}</small
        >
      </template>
      <div v-if="view === 'privacy'" class="bar wrap">
        <small class="grow">{{
          privacyDirty
            ? t("有未保存的更改", "Unsaved changes")
            : t(
                "多邮箱采用共同允许的范围。",
                "Combined accounts use the most restrictive policy.",
              )
        }}</small>
        <button v-if="privacyDirty" @click="undoPrivacy">
          <RotateCcw />{{ t("撤销更改", "Undo") }}
        </button>
        <button
          class="primary"
          :disabled="!privacyDirty"
          @click="update('privacy', access.privacy)"
        >
          <Save />{{ t("保存数据保护设置", "Save protections") }}
        </button>
      </div>
      <div v-if="view === 'retention'" class="panel stack retention">
        <div class="bar wrap">
          <div class="bar period-field">
            <label for="retention-days">{{
              t("日志保留", "Log retention")
            }}</label>
            <div class="bar period-entry">
              <input
                id="retention-days"
                type="number"
                min="0"
                max="3650"
                aria-describedby="period-unit"
                :aria-invalid="!validDays"
                v-model.number="access.days"
              />
              <span id="period-unit">{{ t("天", "days") }}</span>
              <ActionMenu :label="t('常用保留期限', 'Retention presets')">
                <template #trigger="{ show, open }">
                  <button
                    type="button"
                    data-period-options
                    aria-haspopup="menu"
                    :aria-expanded="open"
                    :aria-label="t('常用保留期限', 'Retention presets')"
                    :title="t('常用保留期限', 'Retention presets')"
                    @click="show($event)"
                    @keydown.down.prevent="show($event)"
                    @keydown.up.prevent="show($event)"
                  >
                    <ChevronDown />
                  </button>
                </template>
                <button
                  v-for="n in [0, 7, 30, 90, 180, 365]"
                  :key="n"
                  type="button"
                  role="menuitemradio"
                  :aria-checked="access.days === n"
                  :data-period="n"
                  :disabled="busy"
                  @click="access.days = n"
                >
                  <span class="grow">{{
                    n ? n + t(" 天", " days") : t("仅按条数", "Count only")
                  }}</span>
                  <Check v-if="access.days === n" />
                </button>
              </ActionMenu>
            </div>
          </div>
          <small class="grow" v-if="access.logBytes != null"
            >{{ t("约 ", "Approx. ")
            }}{{ (access.logBytes / 1024).toFixed(1) }} KB</small
          >
          <button
            data-clear-finished
            :disabled="dirty"
            @click="update('clearFinishedLogs', null)"
          >
            <Trash2 />{{ t("清理已结束记录", "Clear finished records") }}
          </button>
        </div>
        <small>{{
          t(
            "执行、审批和模型日志在保存设置和启动时按保留期清理。运行日志在「自动清理」设置。",
            "Execution, approval and model logs follow this period on save and startup. Manage runtime logs under Auto cleanup.",
          )
        }}</small>
        <small
          v-if="
            daysDirty &&
            validDays &&
            access.days > 0 &&
            (!savedDays || access.days < savedDays)
          "
          class="threshold"
        >
          {{
            t(
              "保存后会立即永久清理超过此期限的执行、审批和模型日志。",
              "Saving will permanently remove older execution, approval and model logs immediately.",
            )
          }}
        </small>
        <div class="bar wrap ruled-title">
          <small class="grow">{{
            !validDays
              ? t("请输入 0 至 3650 天", "Enter 0 to 3650 days")
              : daysDirty
                ? t("有未保存的更改", "Unsaved changes")
                : t("0 天表示仅按条数保留", "0 days retains by count only")
          }}</small>
          <button
            v-if="daysDirty"
            data-undo-retention
            @click="
              access.days = savedDays;
              message = '';
            "
          >
            <RotateCcw />{{ t("撤销更改", "Undo") }}
          </button>
          <button
            class="primary"
            :disabled="!validDays || !daysDirty"
            data-retention
            @click="update('retention', access.days)"
          >
            <Save />{{ t("保存日志保留", "Save retention") }}
          </button>
        </div>
      </div>
    </template>
    <template v-if="usage">
      <div class="panel stack budget-panel">
        <h3 class="bar">
          <ChartNoAxesColumn />{{ t("调用与用量", "Calls and usage") }}
        </h3>
        <label class="limit-row ruled-title">
          <span>{{ t("统计范围", "Usage scope") }}</span><select
            data-budget-scope
            :value="key"
            @change="switchKey"
          >
            <option value="">
              {{ t("全局 · 所有密钥", "Global · All keys") }}
            </option>
            <option
              v-for="v in usage.keys"
              :key="v.id"
              :value="v.id"
              :data-provider-icon="v.provider"
            >
              {{ v.name }} · {{ v.model }}
            </option>
          </select>
        </label>
        <label
          class="limit-row"
          v-for="(label, i) in [
            t('每日调用', 'Daily calls'),
            t('每月调用', 'Monthly calls'),
            t('每日 Token', 'Daily tokens'),
            t('每月 Token', 'Monthly tokens'),
          ]"
          :key="i"
        >
          <span>{{ label }}</span>
          <input
            type="text"
            inputmode="numeric"
            :data-limit="i"
            :aria-invalid="!/^[0-9]{0,12}$/.test(limits[i])"
            :placeholder="t('不限', 'Unlimited')"
            v-model="limits[i]"
          />
          <span class="usage-remaining">
            <StatusLabel
              as="small"
              :tone="nearLimit(i) ? 'star' : undefined"
              :class="{ threshold: nearLimit(i) }"
              >{{ t("已用", "Used") }}
              <TokenAmount v-if="i >= 2" :count="usage.used[i] ?? 0" />
              <template v-else>{{ usage.used[i] }}</template>
              <template v-if="nearLimit(i)">
                ·
                {{
                  usage.used[i] >= Number(limits[i])
                    ? t("已达上限", "At limit")
                    : t("接近上限", "Near limit")
                }}</template
              ></StatusLabel
            >
            <span
              v-if="/^[0-9]{1,12}$/.test(limits[i]) && Number(limits[i]) > 0"
              class="quota-track"
              aria-hidden="true"
            >
              <i
                :class="{
                  near: nearLimit(i),
                  full: usage.used[i] >= Number(limits[i]),
                }"
                :style="{
                  width:
                    Math.min(100, (usage.used[i] * 100) / Number(limits[i])) +
                    '%',
                }"
              />
            </span>
          </span>
        </label>
        <label class="limit-row ruled-title"
          ><span>{{ t("预警比例", "Warning") }}</span>
          <select v-model="usage.budget.warning" data-warning>
            <option
              v-for="n in [
                ...new Set([50, 70, 80, 90, 100, usage.budget.warning]),
              ].sort((a, b) => a - b)"
              :value="n"
            >
              {{ n }}%
            </option>
          </select>
        </label>
        <label class="limit-row"
          ><span>{{ t("达到上限", "At limit") }}</span
          ><select v-model="usage.budget.overflow">
            <option value="Alert">{{ t("仅提醒", "Warn only") }}</option>
            <option value="Automation">
              {{ t("暂停自动化", "Pause automation") }}
            </option>
            <option value="All">
              {{ t("暂停全部调用", "Pause all calls") }}
            </option>
          </select></label
        >
      </div>
      <div class="bar budget-note">
        <Info /><small>{{
          t(
            "留空或填 0 表示不限。全局和密钥限额同时生效，按本机日期重置。暂停自动化仅限制收件规则和定时报告。连接测试、重试及按需读取的后续请求分别计次。Token 以返回用量为准，在途请求可能超过上限。",
            "Blank or 0 means unlimited. Global and per-key limits apply together and reset on local dates. Pausing automation affects inbox rules and scheduled reports. Tests, retries and follow-up requests count separately. In-flight requests may exceed the limit.",
          )
        }}</small>
      </div>
      <div v-if="changedBudget" class="bar wrap">
        <StatusLabel
          as="small"
          role="status"
          :tone="validBudget ? 'star' : 'error'"
          class="grow threshold"
          >{{
            validBudget
              ? t("限额有未保存的更改", "Unsaved changes")
              : t("请输入最多 12 位非负整数", "Enter up to 12 digits")
          }}</StatusLabel
        >
        <button data-budget-undo @click="undoBudget">
          <RotateCcw />{{ t("撤销更改", "Undo") }}
        </button>
        <button
          class="primary"
          :disabled="!validBudget"
          data-budget
          @click="saveBudget"
        >
          <Save />{{ t("保存限额", "Save limits") }}
        </button>
      </div>
      <template v-for="(g, i) in usageGroups" :key="i">
        <section class="panel stack token-panel" v-if="!i || g.values.length">
          <template v-if="!i">
            <div class="bar wrap token-heading">
              <Sparkles />
              <h3 class="grow">{{ t("累计 Token", "Total tokens") }}</h3>
              <b data-total-tokens><TokenAmount :count="usage.total ?? 0" /></b>
            </div>
            <small>{{
              t(
                "按 API Key 分别统计，包含连接测试。只计入服务返回的用量，实际费用以供应商账单为准。",
                "Per key, including tests. Only reported usage is counted. Refer to your provider for billing.",
              )
            }}</small>
            <small
              v-if="!g.values.length && !usage.others?.length"
              class="ruled-title"
              >{{
                t(
                  "暂无密钥。添加 API Key 后，可在这里查看每条密钥的用量。",
                  "Add an API key to view usage.",
                )
              }}</small
            >
          </template>
          <h3 v-else>{{ g.title }}</h3>
          <small v-if="g.legacy">{{
            t(
              "旧版仅记录了供应商合计。这部分用量已计入累计 Token，无法拆分到具体密钥。",
              "Legacy totals are included once, by provider only.",
            )
          }}</small>
          <div
            v-for="(v, j) in g.values"
            :key="j"
            class="bar wrap ruled-title key-usage"
          >
            <ProviderMark :provider="v.provider" />
            <div class="grow">
              <div class="bar wrap">
                <b>{{ v.name }}</b><small v-if="!g.legacy">{{
                  v.provider
                }}</small
                ><span class="key-active" v-if="v.active">{{
                  t("使用中", "Active")
                }}</span>
              </div>
              <small
                >{{ t("调用", "Calls") }} {{ v.totals?.calls ?? 0 }} ·
                <StatusLabel :tone="v.totals?.errors ? 'error' : undefined"
                  >{{ t("失败", "Failures") }}
                  {{ v.totals?.errors ?? 0 }}</StatusLabel
                >
                ·
                {{ t("未报用量", "Unreported") }}
                {{ v.totals?.missing ?? 0 }}</small
              >
            </div>
            <div class="token-count">
              <b>
                <TokenAmount
                  :count="(v.totals?.input ?? 0) + (v.totals?.output ?? 0)"
                />
                Token
              </b>
              <small>
                {{ t("输入", "Input") }}
                <TokenAmount :count="v.totals?.input ?? 0" /> 　/　{{
                  t("输出", "Output")
                }}
                <TokenAmount :count="v.totals?.output ?? 0" />
              </small>
            </div>
          </div>
        </section>
      </template>
    </template>
    <template v-if="view === 'calls' || view === 'audit'">
      <h3 class="bar" v-if="view === 'audit'">
        <History />{{ t("权限操作记录", "Permission history") }}
      </h3>
      <small v-if="view === 'audit'">{{
        t(
          "最近 200 条授权决策和设置变更，仅保存在本机。模型执行结果可在 AI 助手的调用日志查看。",
          "The last 200 decisions and changes are stored locally. Model results appear in AI call logs.",
        )
      }}</small>
      <div class="bar">
        <small class="grow"
          >{{ entries.length }} {{ t("条记录", "records") }}</small
        ><button @click="load"><RefreshCw />{{ t("刷新", "Refresh") }}</button>
      </div>
      <div class="panel rows">
        <small v-if="!entries.length" class="audit-empty">{{
          view === "audit"
            ? t("暂无权限操作记录", "No permission history")
            : t("暂无调用记录", "No calls yet")
        }}</small>
        <div v-for="v in entries.slice(0, limit)" class="bar wrap">
          <ScrollText v-if="view === 'audit'" data-status="info" />
          <div v-if="view === 'audit'" class="grow audit-entry">
            <b>{{ v.action }}</b><small>{{ v.result }}</small>
          </div>
          <template v-else
            ><b>{{ v.task }} · {{ v.model }} · {{ v.name }}</b
            ><small :class="{ danger: v.failed }"
              >{{ v.failed ? t("失败", "Failed") : t("成功", "Succeeded") }} ·
              {{ v.ms }} ms · {{ v.input ?? "—" }} /
              {{ v.output ?? "—" }} Token</small
            ></template
          >
          <small>{{ new Date(v.time * 1000).toLocaleString() }}</small>
        </div>
      </div>
      <button v-if="entries.length > limit" @click="limit += 50">
        {{ t("加载更多", "Load more") }}
      </button>
    </template>
    <small v-if="message" role="status">{{ message }}</small>
  </fieldset>
</template>

<style scoped>
.control .limit-row input,
.control .limit-row small,
.control .token-count,
.control [data-total-tokens] {
  font-variant-numeric: tabular-nums;
}
.control .key-usage :is(b, small) {
  overflow-wrap: anywhere;
}
.control .key-usage .grow {
  min-width: min(120px, 100%);
}

.control .privacy-fields {
  padding: 14px;
  gap: 10px;
}
.privacy-fields button {
  min-width: 62px;
  height: 30px;
}
.privacy-target span,
[data-privacy-preview] {
  min-width: 0;
  overflow-wrap: anywhere;
}
.privacy-target small {
  display: block;
}
.privacy-target input {
  flex: none;
}

.control .audit-entry {
  min-width: 0;
  overflow-wrap: anywhere;
}
.control .audit-entry small {
  display: block;
  margin-top: 4px;
}
.control .audit-empty {
  display: block;
  text-align: center;
  padding: 22px;
}
.control .panel.rows > small:not(.audit-empty) {
  display: block;
  padding-block: var(--space-sm);
  line-height: 1.5;
  overflow-wrap: anywhere;
}
.control .period-field label {
  padding: 0;
}
.control .period-entry {
  gap: var(--space-xs);
}
.control .retention input[type="number"] {
  width: 84px;
  font-variant-numeric: tabular-nums;
}
.control [data-period-options] {
  width: var(--control-height);
  padding: 0;
}
.control [data-period-options][aria-expanded="true"] {
  color: var(--accent);
  background: var(--selected);
}
.control .permission-card select[data-level] {
  width: 136px;
  flex: none;
}
.control .policy-presets {
  gap: 10px;
}
.control .permission-title {
  min-height: 40px;
}

.control {
  min-width: 0;
}
.control h3.bar {
  gap: 8px;
  font-size: 14px;
}
.control h3.bar svg,
.control .scope-picker > svg,
.token-heading svg,
.permission-title > svg:first-child,
.expected svg {
  color: var(--accent);
}
.control .scope-picker {
  gap: 10px;
}
.scope-picker label.grow {
  flex: 1 1 225px;
  min-width: 0;
  display: flex;
  gap: 12px;
}
.scope-picker label select {
  flex: 1;
  min-width: 0;
  max-width: 330px;
}
.scope-picker > select {
  max-width: 100%;
  min-width: 0;
}
.control .expected {
  line-height: 1.5;
  border-top: 1px solid var(--line);
  padding-top: 12px;
}
.control .policy-presets {
  display: grid;
  grid-template-columns: auto minmax(0, 1fr);
  align-items: center;
  column-gap: 16px;
}
.policy-presets small {
  grid-column: 1/-1;
}
.control .policy-presets .bar.wrap {
  justify-content: flex-end;
}
.control .policy-presets button[aria-pressed="true"] {
  background: var(--selected);
  color: var(--accent);
}
.control .permission-title {
  min-height: 40px;
  white-space: normal;
}
.control .permission-title .grow {
  min-width: 0;
  overflow-wrap: anywhere;
}
.control .decision-counts {
  display: flex;
  gap: 12px;
  font-variant-numeric: tabular-nums;
  flex-wrap: wrap;
}
.decision-counts span {
  display: inline-flex;
  align-items: center;
  gap: 5px;
  white-space: nowrap;
}
.decision-counts i {
  height: 7px;
  width: 7px;
  border-radius: 50%;
  background: currentColor;
}
.permission-card .bar > .grow b {
  font-weight: 500;
}
.permission-card .bar > .grow small {
  line-height: 1.45;
}
.control .decision-actions {
  position: sticky;
  bottom: 0;
  z-index: 2;
  padding: 10px 0;
  background: var(--page);
}
.control [data-privacy-preview] {
  padding: 9px 10px;
  border-radius: 8px;
  background: var(--field);
  line-height: 1.5;
}
.control .usage-remaining {
  min-width: 0;
  display: flex;
  align-items: center;
  gap: 12px;
  flex-wrap: wrap;
}
.control .quota-track {
  display: block;
  flex: 1 1 60px;
  max-width: 170px;
  height: 5px;
  overflow: hidden;
  background: var(--line);
  border-radius: 8px;
}
.quota-track i {
  display: block;
  height: 100%;
  background: var(--accent);
}
.quota-track i.near {
  background: var(--star);
}
.quota-track i.full {
  background: var(--error);
}
.control .key-usage {
  row-gap: 8px;
}
.key-usage .token-count small,
.key-usage > .grow > small {
  margin-top: 5px;
}
@container (max-width:550px) {
  .control .policy-presets {
    display: flex;
    align-items: stretch;
  }
  .control .policy-presets .bar.wrap {
    justify-content: flex-start;
  }
  .control .permission-title {
    flex-wrap: wrap;
    gap: 6px;
    padding-block: 10px;
  }
  .control .decision-counts {
    order: 2;
    flex-basis: 100%;
    padding-left: 24px;
  }
  .control .permission-card > .bar {
    flex-wrap: wrap;
  }
  .control .permission-card > .bar .grow {
    flex-basis: calc(100% - 32px);
  }
  .control .permission-card select[data-level] {
    margin-left: auto;
  }
  .control .scope-picker > select {
    width: 100%;
  }
}
@container (max-width:410px) {
  .control .usage-remaining {
    grid-column: 2;
  }
}
</style>
