<script setup lang="ts">
// 邮箱编辑与 OAuth，设备码只在当前授权期间显示。@author Andersen
import { confirmEnter } from "../../shared/composables/keyboard";
import {
  ref,
  computed,
  reactive,
  onMounted,
  nextTick,
  onBeforeUnmount,
  watch,
} from "vue";
import { providerIcon } from "../tasks/planner";
import SkippedMessages from "./SkippedMessages.vue";
import DeliveryDetails from "./DeliveryDetails.vue";
import { deliveryTime, modeTitle } from "./delivery";
import DeliverySettings from "./DeliverySettings.vue";
import AccountRoute from "./AccountRoute.vue";
import MailBadge from "../../shared/icons/MailBadge.vue";
import {
  MailPlus,
  CircleAlert,
  LockKeyhole,
  ChevronLeft,
  Search,
  ExternalLink,
  Mail,
  Plus,
  X,
  KeyRound,
  Check,
  CloudDownload,
  ChevronDown,
  ChevronUp,
  Ellipsis,
  Pencil,
  Trash2,
  Link2,
  Unplug,
  Send,
  Inbox,
  Save,
  ToggleRight,
  ToggleLeft,
  ShieldCheck,
  Star,
  Archive,
  MailWarning,
  RefreshCw,
  RotateCcw,
} from "lucide-vue-next";
import {
  call,
  initial,
  pulse,
  dismissError,
  isCancelled,
  msg,
  connectionTestLabel,
  type Account,
} from "../../bridge";
const emit = defineEmits<{
  changed: [];
  dirty: [boolean];
  status: [string];
  help: [{ topic: string; provider?: string }];
}>();
import { mailProvider } from "../../app/providers";
const prefs = computed(() => initial.value!);
const providers = computed(() => prefs.value.providers.map(mailProvider));
const application = ref(false);
// 筛选仅在本地执行，保留原始对象和下标，确保邮箱操作对应正确账号。
const accountQuery = ref("");
// 只在筛选词提交之后回到列表开头，不替换输入节点或打断输入法。
const results = ref<HTMLElement>();
watch(
  accountQuery,
  () => {
    if (results.value) results.value.scrollTop = 0;
  },
  { flush: "post" },
);
const searchable = computed(() => prefs.value.accounts.length >= 5);
const visibleAccounts = computed(() => {
  const query = accountQuery.value.trim().toLowerCase();
  return prefs.value.accounts
    .filter(
      (a) =>
        !query || !searchable.value || a.email.toLowerCase().includes(query),
    )
    .map((a) => ({ ...a, ...pulse.value.deliveries?.[a.key] }));
});
watch(searchable, (v) => {
  if (!v) accountQuery.value = "";
});
const allSimulated = computed(
  () =>
    prefs.value.accounts.some((a) => a.enabled) &&
    prefs.value.accounts.every((a) => !a.enabled || a.simulated),
);
// 单账号同步不改变左下角的邮箱视图。宿主仍会逐一校验启用状态、凭据和账号范围。
// 同一时间仅展开一个邮箱，避免大量邮箱同时查询日志。
const expandedKey = ref("");
// 收起后把键盘焦点交回同一个邮箱。
function closeDetails(key: string) {
  expandedKey.value = "";
  results.value
    ?.querySelectorAll<HTMLButtonElement>("[data-delivery-details]")
    .forEach((button) => {
      if (button.dataset.deliveryDetails === key) button.focus();
    });
}
const refreshing = reactive(new Set<string>());
function syncing(a: Account) {
  return (
    !!a.recovering ||
    refreshing.has(a.key) ||
    a.reception === "checking" ||
    a.reception === "queued" ||
    (pulse.value.syncing && a.syncLevel === "syncing")
  );
}
// 不为未登录、停用和离线样本账号提供网络同步入口。
function canSync(a: Account) {
  return a.enabled && !a.simulated && a.hasCredential;
}
// 等待宿主完成，轮询间隙也要立即反馈，并阻止连续点击重复提交。
async function syncAccount(a: Account) {
  if (!canSync(a) || waiting.value || syncing(a) || a.reception === "limited")
    return;
  refreshing.add(a.key);
  notice.value = "";
  try {
    await call("syncAccount", { key: a.key });
  } finally {
    refreshing.delete(a.key);
  }
}
// 仅根据宿主是否已有凭据展示状态，未读取任何密钥。
function accountStatus(a: Account) {
  const result = lastResult(a);
  if (!canSync(a) || syncing(a) || !a.reception) return result;
  const next = ["limited", "retry"].includes(a.reception)
    ? deliveryTime(a.nextCheck)
    : "";
  const labels: Record<string, string> = {
    fallback:
      a.liveState === "compatible"
        ? msg("ui.accounts.scheduledCompatibilityMode")
        : a.lastSuccess && a.syncLevel === "ok"
          ? msg("ui.accounts.receivingMailOnASchedule")
          : msg("ui.accounts.scheduledTemporarily"),
    disabled: msg("ui.accounts.enableImap"),
    offline: msg("ui.accounts.waitingForNetwork"),
    limited:
      msg("ui.accounts.providerRateLimit") +
      (a.nextCheck ? " · " + next + msg("ui.accounts.retry") : ""),
    live: msg("ui.accounts.live"),
    connecting: msg("ui.accounts.connecting"),
    poll: msg("ui.accounts.adaptiveChecks"),
    fixed: a.deliveryMode
      ? modeTitle(a.deliveryMode)
      : msg("ui.accounts.scheduled"),
    waiting: msg("ui.accounts.temporarilyCheckingMoreOften"),
    manual: msg("ui.accounts.manual"),
    paused: msg("ui.accounts.automaticChecksPaused"),
    login: msg("ui.accounts.signInAgain"),
    retry:
      msg("ui.accounts.checkFailed") +
      (a.nextCheck
        ? " · " + next + msg("ui.accounts.retry2")
        : msg("ui.accounts.retryingSoon")),
  };
  if (
    ["disabled", "login", "offline", "limited", "retry"].includes(a.reception)
  )
    return [
      labels[a.reception],
      a.lastSuccess
        ? msg("ui.accounts.lastCheck") + deliveryTime(a.lastSuccess)
        : "",
    ]
      .filter(Boolean)
      .join(" · ");
  return [labels[a.reception], result].filter(Boolean).join(" · ");
}
// 独立保留联动错误和收件跳过原因。
function lastResult(a: Account) {
  if (a.recovering) return msg("ui.accounts.syncingOneSkippedMessage");
  if (a.reception === "queued") return msg("ui.accounts.queued");
  if (syncing(a)) return msg("ui.accounts.syncingThisAccount");
  const hint = !a.enabled
    ? msg("ui.accounts.disabledNoMailActivity")
    : a.simulated
      ? msg("ui.accounts.offlineSampleLocalDeliveryOnly")
      : a.syncLevel === "syncing"
        ? msg("ui.accounts.syncing")
        : a.syncStatus
          ? a.syncStatus
          : a.oauth
            ? msg("ui.accounts.oauthAuthorizedWaitingForSync")
            : a.hasCredential
              ? msg("ui.accounts.appPasswordSavedWaitingForSync")
              : a.hasCredential === false
                ? msg("ui.accounts.notSignedInLocalMailOnly")
                : (providers.value.find((p) => p.id === a.provider)?.name ??
                  "");
  return (a.link?.enabled ? msg("ui.accounts.linked") : "") + hint;
}
// 只给尚待处理的写回单独着色，不把正常收信、联动开关或限额说明当作异常。
function linkWarning(a: Account) {
  return a.enabled && !a.simulated && !syncing(a) && a.linkError
    ? msg("ui.accounts.linkError") + a.linkError
    : "";
}
function closeMenu(event: MouseEvent) {
  const menu = (event.currentTarget as HTMLElement).closest("details");
  if (menu && (event.target as Element).closest("button")) menu.open = false;
}
function configure() {
  edit();
  picking.value = false;
  preset(providers.value.find((v) => v.id === "outlook")?.id ?? form.provider);
  application.value = true;
}
const editing = ref(false),
  waiting = ref(false),
  notice = ref("");
const form = reactive({
  index: undefined as number | undefined,
  icon: { glyph: "initial", tone: "gray" },
  key: "",
  email: "",
  provider: "",
  imap: "",
  smtp: "",
  secret: "",
  client: "",
  clientSecret: "",
  tenant: "",
  directory: "",
  route: "Direct",
  proxyEndpoint: "",
});
type LoginTemplate = { id: string; tenant: string | { Directory: string } };
const oauth = ref<{
  templates: LoginTemplate[];
  managed: LoginTemplate | null;
  blockDevice: boolean;
}>();
const provider = computed(() =>
  providers.value.find((v) => v.id === form.provider),
);
const advanced = ref(false),
  loginPending = ref(false),
  secretInput = ref<HTMLInputElement>(),
  browserButton = ref<HTMLButtonElement>();
let disposed = false;
onBeforeUnmount(() => {
  disposed = true;
  if (loginPending.value) void call("cancelLogin");
  form.secret = form.clientSecret = "";
});
const microsoft = computed(() => ["outlook", "m365"].includes(form.provider));
// 登录方式互斥，提交表单前销毁另一种登录方式的敏感输入。
// 编辑表单较长时，设备码和取消入口也需始终可达。
const progress = ref<HTMLElement>();
watch(loginPending, (active) => {
  if (active)
    nextTick(() => progress.value?.scrollIntoView({ block: "nearest" }));
});
const googleLogin = ref(false),
  optionsOpen = ref(false),
  deviceLogin = ref(false);
const supportsGoogle = computed(
  () => form.provider === "gmail" && provider.value?.oauth != null,
);
const browserLogin = computed(
  () => microsoft.value || (supportsGoogle.value && googleLogin.value),
);
async function toggleGoogle() {
  if (waiting.value || !supportsGoogle.value) return;
  if (form.secret || form.clientSecret) await call("discardRules");
  if (disposed || waiting.value || !supportsGoogle.value) return;
  form.secret = form.clientSecret = form.client = "";
  googleLogin.value = !googleLogin.value;
  optionsOpen.value =
    googleLogin.value && !provider.value?.oauth && !canReuse.value;
  notice.value = "";
  await nextTick();
  if (googleLogin.value) address.value?.focus();
  else secretInput.value?.focus();
}
function preset(id: string) {
  const p = providers.value.find((v) => v.id === id);
  if (!p) return;
  advanced.value = id === "custom";
  googleLogin.value = id === "gmail" && !!p.oauth;
  optionsOpen.value = false;
  Object.assign(form, {
    provider: id,
    imap: p.imap,
    smtp: p.smtp,
    secret: "",
    client: "",
    clientSecret: "",
    tenant: "",
    directory: "",
  });
}
const picking = ref(false);
const address = ref<HTMLInputElement>();
const duplicate = computed(() =>
  prefs.value.accounts.find(
    (a) =>
      a.index !== form.index &&
      a.email.toLowerCase() === form.email.toLowerCase(),
  ),
);
// 配置比较不包含密码和应用密钥。仅大小写发生变化时沿用已保存的地址与凭据。
const current = computed(() =>
  prefs.value.accounts.find(
    (a) => a.key === form.key && a.index === form.index,
  ),
);
const unchangedAddress = computed(
  () => current.value?.email.toLowerCase() === form.email.trim().toLowerCase(),
);
const changedServers = computed(
  () =>
    !!current.value &&
    (!unchangedAddress.value ||
      current.value.imap !== form.imap ||
      current.value.smtp !== form.smtp),
);
const stored = computed(
  () => !!(current.value?.hasCredential || current.value?.oauth),
);
const snapshot = () =>
  JSON.stringify([
    form.provider,
    form.email.toLowerCase(),
    form.imap,
    form.smtp,
    form.icon.glyph,
    form.icon.tone,
    form.route,
    ["Http", "Socks5"].includes(form.route) ? form.proxyEndpoint : "",
    form.client,
    form.tenant,
    form.directory,
  ]);
const baseline = ref("");
const editDirty = computed(
  () =>
    editing.value &&
    !application.value &&
    (!!form.secret ||
      !!form.clientSecret ||
      (form.index != null && baseline.value !== snapshot())),
);
// 仅向宿主声明复用意图。是否能沿用原桌面应用由宿主按账号、端点和授权提供方复核。
const canReuse = computed(
  () =>
    !!current.value?.oauth &&
    !(microsoft.value && oauthManaged()) &&
    !changedServers.value &&
    current.value.provider === form.provider,
);
const reuseOAuth = computed(
  () => browserLogin.value && canReuse.value && !optionsOpen.value,
);
const oauthReady = computed(() => {
  if (reuseOAuth.value) return true;
  if (supportsGoogle.value)
    return form.client.trim()
      ? !!form.clientSecret.trim()
      : !!provider.value?.oauth && !form.clientSecret;
  return (
    !!(
      provider.value?.oauth ||
      form.client.trim() ||
      (microsoft.value && oauthManaged())
    ) &&
    (form.tenant !== "directory" || !!form.directory.trim())
  );
});
function resetAddress() {
  form.email = form.secret = form.clientSecret = "";
  nextTick(() => address.value?.focus());
}
const known = computed(() => {
  if (!/^[^@\s]+@[^@\s]+$/.test(form.email)) return;
  const domain = form.email.split("@")[1].toLowerCase();
  return providers.value.find((p) => p.domains?.includes(domain));
});
const groups = computed(() =>
  [
    {
      title: msg("ui.accounts.popularAccounts"),
      ids: ["gmail", "outlook", "icloud", "qq", "163", "126", "yeah", "yahoo"],
    },
    {
      title: msg("ui.accounts.businessAccounts"),
      ids: ["m365", "tencent", "aliyun", "feishu"],
    },
  ].map((g) => ({
    ...g,
    providers: g.ids.flatMap((id) =>
      providers.value.filter((p) => p.id === id),
    ),
  })),
);
function detail(id: string, oauth: boolean | null) {
  if (id === "m365" || id === "outlook") {
    if (!oauth && !oauthManaged()) return msg("ui.accounts.clientIdRequired");
    return id === "m365"
      ? msg("ui.accounts.workOrSchoolSignIn")
      : msg("ui.accounts.personalSignIn");
  }
  if (id === "qq") return msg("ui.accounts.includesFoxmail");
  if (id === "gmail" && oauth) return msg("ui.accounts.browserSignIn");
  return ["icloud", "gmail", "yahoo"].includes(id)
    ? msg("ui.accounts.appPassword")
    : msg("ui.accounts.authorizationCode");
}
function oauthManaged() {
  return !!oauth.value?.managed;
}
// 主动更换服务商时保留地址和网络选择，销毁未提交的凭据。
function switchProvider() {
  if (waiting.value) return;
  form.secret =
    form.clientSecret =
    form.client =
    form.tenant =
    form.directory =
      "";
  notice.value = "";
  application.value = false;
  picking.value = true;
  nextTick(() => address.value?.focus());
}
async function closeEditor() {
  if (waiting.value) return;
  if (editDirty.value) await call("discardRules");
  form.secret = form.clientSecret = form.client = "";
  notice.value = "";
  editing.value = false;
}
function pick(id: string) {
  preset(id);
  notice.value = "";
  picking.value = false;
  nextTick(() => address.value?.focus());
}
async function identify() {
  if (waiting.value || !form.email) return;
  if (duplicate.value) return renewDuplicate();
  if (known.value) return pick(known.value.id);
  await probe("discover");
  picking.value = false;
  nextTick(() => address.value?.focus());
}
async function renewDuplicate() {
  const target = duplicate.value;
  if (waiting.value || !target) return;
  if (editDirty.value) await call("discardRules");
  edit(target, true);
}
async function back() {
  if (waiting.value) return;
  if (editDirty.value) await call("discardRules");
  form.secret = form.clientSecret = form.client = "";
  notice.value = "";
  if (!picking.value && form.index == null && !application.value) {
    picking.value = true;
    nextTick(() => address.value?.focus());
  } else editing.value = false;
}
function edit(a?: Account, renew = false) {
  picking.value = !a;
  const own = a && prefs.value.proxy.overrides?.[a.key];
  preset(a?.provider ?? prefs.value.providers[0].id);
  Object.assign(form, {
    email: a?.email ?? "",
    icon: { ...(a?.icon ?? { glyph: "initial", tone: "gray" }) },
    key: a?.key ?? "",
    index: a?.index,
    route:
      own?.[0] ??
      (a && prefs.value.proxy.selected.includes(a.key) ? "Shared" : "Direct"),
    proxyEndpoint: own?.[1] ?? "",
  });
  if (a) {
    form.imap = a.imap;
    form.smtp = a.smtp;
    if (a.provider === "gmail") googleLogin.value = a.oauth;
  }
  notice.value = "";
  baseline.value = snapshot();
  application.value = false;
  editing.value = true;
  // 重新登录只定位到对应凭据操作，不主动发起授权。
  nextTick(() => {
    const target = browserLogin.value ? browserButton.value : secretInput.value;
    (renew && target && !target.disabled ? target : address.value)?.focus();
  });
}
async function load() {
  oauth.value = await call("config", { page: "accounts" });
}
async function act(action: string, a: Account, smtp = false) {
  if (waiting.value || (action === "clear" && editDirty.value)) return;
  waiting.value = true;
  notice.value = "";
  try {
    const msg = await call<string>("account", {
      action,
      index: a?.index,
      key: a?.key,
      smtp,
    });
    notice.value = msg || "";
    if (action === "verify") return;
    if (action === "clear" && editing.value) editing.value = false;
    emit("changed");
  } finally {
    waiting.value = false;
  }
}
async function submit(mode: string) {
  if (waiting.value) return;
  if (duplicate.value) return;
  if (!form.email && (mode === "connect" || mode === "local")) {
    address.value?.focus();
    notice.value = msg("ui.accounts.enterAnEmailAddress");
    return;
  }
  waiting.value = true;
  notice.value = "";
  try {
    const oauthLogin = mode === "browser" || mode === "device";
    loginPending.value = oauthLogin;
    deviceLogin.value = mode === "device";
    const secret =
      form.provider === "custom" ? form.secret : form.secret.trim();
    if (
      mode === "connect" &&
      !secret &&
      (!stored.value || changedServers.value)
    ) {
      notice.value = msg("ui.accounts.enterAnAppPasswordOrSignIn");
      secretInput.value?.focus();
      return;
    }
    await call(oauthLogin ? "authorize" : "account", {
      ...form,
      email: unchangedAddress.value ? current.value!.email : form.email.trim(),
      action: "save",
      reuseOAuth: oauthLogin && reuseOAuth.value,
      clientSecret:
        oauthLogin && !microsoft.value && !reuseOAuth.value
          ? form.clientSecret.trim()
          : "",
      ...(oauthLogin && reuseOAuth.value
        ? { client: "", tenant: "", directory: "" }
        : {}),
      secret: oauthLogin ? "" : secret,
      device: mode === "device",
      connect: mode === "connect",
    });
    loginPending.value = false;
    editing.value = false;
    emit("changed");
    if (mode !== "local" && prefs.value.delivery?.mode !== "manual")
      await call("sync");
  } catch (e) {
    if (disposed || isCancelled(e)) return;
    throw e;
  } finally {
    loginPending.value = false;
    deviceLogin.value = false;
    form.secret = "";
    form.clientSecret = "";
    waiting.value = false;
  }
}
function tenantLabel(tenant: LoginTemplate["tenant"]) {
  if (typeof tenant !== "string")
    return msg("ui.accounts.directory") + tenant.Directory;
  if (tenant === "Organizations") return msg("ui.accounts.organizations");
  if (tenant === "Personal") return msg("ui.accounts.personal");
  return msg("ui.accounts.personalAndOrganization");
}
// 限于管理页移除清单中的指定项，不依据编辑中的目录或 ID 推断删除目标。
async function template(item?: LoginTemplate) {
  if (
    waiting.value ||
    !microsoft.value ||
    oauth.value?.managed ||
    (item && !application.value)
  )
    return;
  waiting.value = true;
  notice.value = "";
  try {
    const scope = item?.tenant;
    await call("settings", {
      action: "template",
      provider: form.provider,
      client: item?.id ?? form.client,
      tenant: !scope
        ? form.tenant
        : typeof scope === "string"
          ? scope.toLowerCase()
          : "directory",
      directory: !scope
        ? form.directory
        : typeof scope === "string"
          ? ""
          : scope.Directory,
      remove: !!item,
    });
    await load();
    notice.value = item
      ? msg("ui.accounts.templateRemovedAuthorizationsRemain")
      : msg("ui.accounts.localTemplateSaved");
  } finally {
    waiting.value = false;
  }
}
function apply(id: string, tenant: string | { Directory: string }) {
  form.client = id;
  form.tenant = typeof tenant === "string" ? tenant.toLowerCase() : "directory";
  form.directory = typeof tenant === "string" ? "" : tenant.Directory;
}
onMounted(async () => {
  if (!prefs.value.accounts.length) edit();
  await load();
});
// 编辑只需邮箱身份、可用状态和联动设置，不能复制心跳中的响应式目录对象。
type LinkDraft = Pick<
  Account,
  "index" | "key" | "email" | "enabled" | "hasCredential" | "simulated" | "link"
>;
const link = ref<LinkDraft>();
// 顺序与 Rust LinkSettings.confirm 保持一致，关闭总开关时保留各操作的选择。
const ops = [
  ["star", Star, msg("ui.accounts.star"), msg("ui.accounts.addOrRemoveAStar")],
  [
    "seen",
    Mail,
    msg("ui.accounts.readStatus"),
    msg("ui.accounts.includesBothAutomaticAndManualChanges"),
  ],
  [
    "archive",
    Archive,
    msg("ui.common.archive"),
    msg("ui.accounts.archiveOnTheServerOrReturnTo"),
  ],
  [
    "junk",
    MailWarning,
    msg("ui.accounts.junk"),
    msg("ui.accounts.moveBetweenJunkAndInbox"),
  ],
  [
    "trash",
    Trash2,
    msg("ui.accounts.deleteAndRestore"),
    msg("ui.accounts.restoreFromTrashBeforeYourProviderEmpties"),
  ],
] as const;
const originalLink = ref("");
const linkDirty = computed(
  () => !!link.value && JSON.stringify(link.value.link) !== originalLink.value,
);
// 返回与跨设置页共用同一放弃确认。撤销只修改此处的本地副本。
watch(
  () => linkDirty.value || editDirty.value,
  (value) => {
    if (!disposed) emit("dirty", value);
  },
  { flush: "sync" },
);
async function closeLinks() {
  if (waiting.value) return;
  if (linkDirty.value) await call("discardRules");
  link.value = undefined;
}
function undoLinks() {
  if (link.value) link.value.link = JSON.parse(originalLink.value);
}
function linkTo(a: Account) {
  notice.value = "";
  originalLink.value = JSON.stringify(a.link);
  const { index, key, email, enabled, hasCredential, simulated } = a;
  link.value = {
    index,
    key,
    email,
    enabled,
    hasCredential,
    simulated,
    link: { ...a.link, confirm: [...a.link.confirm] },
  };
}
async function linkSave() {
  if (!linkDirty.value || waiting.value) return;
  const a = link.value!;
  waiting.value = true;
  try {
    const latest = prefs.value.accounts.find(
      (v) => v.key === a.key && v.index === a.index,
    );
    if (!latest || JSON.stringify(latest.link) !== originalLink.value) {
      notice.value = msg("ui.accounts.linkSettingsChangedGoBackAndReopen");
      return;
    }
    await call("account", {
      action: "link",
      value: a.link,
      index: a.index,
      key: a.key,
    });
    link.value = undefined;
    emit("changed");
  } finally {
    waiting.value = false;
  }
}
async function probe(action: string, outgoing = false) {
  waiting.value = true;
  try {
    const { email, imap, smtp, route, proxyEndpoint } = form;
    const r = await call<{
      imap: string;
      smtp: string;
      provider: string;
      source: string;
    }>("account", {
      action,
      email,
      imap,
      smtp,
      route,
      proxyEndpoint,
      outgoing,
    });
    if (action === "discover") {
      preset(r.provider);
      form.imap = r.imap;
      form.smtp = r.smtp;
      notice.value = r.source;
    } else notice.value = msg("ui.accounts.connected");
  } finally {
    waiting.value = false;
  }
}
// 仅按钮手势读取一次，手动配置保留原始空格。授权码不写入日志或提示。
async function pasteSecret() {
  const input = secretInput.value;
  if (!input) return;
  input.focus();
  let value: string;
  try {
    value = await navigator.clipboard.readText();
  } catch {
    if (input === secretInput.value)
      notice.value = msg("ui.accounts.useTheSystemPasteShortcutInThe");
    return;
  }
  if (disposed || waiting.value || input !== secretInput.value) return;
  if (form.provider !== "custom") value = value.trim();
  if (!value || /[\u0000-\u001f\u007f-\u009f]/u.test(value)) {
    notice.value = msg("ui.accounts.copyASingleLineAppPassword");
    return;
  }
  notice.value = "";
  form.secret = value;
}
watch(
  [editing, picking, link, provider, application],
  () => {
    emit(
      "help",
      editing.value && !application.value
        ? {
            topic: "add",
            provider: picking.value ? undefined : provider.value?.id,
          }
        : { topic: link.value ? "link" : "accounts" },
    );
    dismissError();
    emit(
      "status",
      editing.value && !picking.value && provider.value && !application.value
        ? provider.value.name + msg("ui.accounts.serversConfigured")
        : "",
    );
  },
  { flush: "post" },
);
</script>
<template>
  <div v-if="editing" class="bar account-heading">
    <button
      :aria-label="msg('ui.accounts.back')"
      :disabled="waiting"
      @click="back"
    >
      <ChevronLeft />
    </button>
    <h2>
      {{
        application
          ? msg("ui.accounts.microsoftAppSettings")
          : form.index == null
            ? msg("ui.common.addAccount")
            : msg("ui.accounts.editAccount")
      }}
    </h2>
    <template v-if="!picking && !application && provider">
      <span class="grow" />
      <span class="bar provider-current"
        ><img
          v-if="provider.id !== 'custom'"
          :src="providerIcon(provider.id)"
          width="24"
          height="24"
          alt=""
        />{{ provider.name }}</span
      >
      <button :disabled="waiting" data-change-provider @click="switchProvider">
        <ChevronDown />{{ msg("ui.accounts.change") }}
      </button>
    </template>
  </div>
  <div v-else-if="!link" class="bar wrap account-toolbar">
    <h2>{{ msg("ui.common.accounts") }}</h2>
    <small class="grow"
      >{{ prefs.accounts.filter((v) => v.enabled).length }} /
      {{ prefs.accounts.length }} {{ msg("ui.accounts.enabled") }}</small
    >
    <template v-if="!editing"
      ><button :disabled="waiting" @click="configure">
        <KeyRound />{{ msg("ui.accounts.appSettings") }}</button
      ><button class="primary" :disabled="waiting" @click="edit()">
        <Plus />{{ msg("ui.common.addAccount") }}
      </button></template
    >
  </div>
  <template v-if="!editing && !link">
    <DeliverySettings />
    <small v-if="allSimulated">{{
      msg("ui.accounts.allEnabledAccountsUseLocalSampleMail")
    }}</small>
    <div v-if="searchable" class="bar account-search">
      <Search aria-hidden="true" /><input
        type="search"
        class="grow"
        v-model="accountQuery"
        :placeholder="msg('ui.accounts.filterByEmailAddress')"
        :aria-label="msg('ui.accounts.filterByEmailAddress')"
        autocomplete="off"
        @keydown.esc.stop="
          !$event.isComposing && $event.keyCode !== 229 && (accountQuery = '')
        "
      /><small role="status"
        >{{ visibleAccounts.length }} / {{ prefs.accounts.length }}</small
      >
    </div>
    <div
      class="panel rows account-list pinned-results"
      v-if="prefs.accounts.length"
      ref="results"
      role="region"
      :aria-label="msg('ui.accounts.accountList')"
      tabindex="0"
    >
      <div class="bar search-empty" v-if="!visibleAccounts.length">
        <small class="grow">{{
          msg("ui.accounts.noMatchingAccounts")
        }}</small><button @click="accountQuery = ''">
          <X />{{ msg("ui.common.clearFilter") }}
        </button>
      </div>
      <div
        class="bar account-row"
        v-for="a in visibleAccounts"
        :key="a.key"
        :class="{ 'account-off': !a.enabled }"
      >
        <MailBadge :account="a" :size="34" />
        <div class="grow ellipsis">
          <b class="ellipsis" :title="a.email">{{ a.email }}</b>
          <small
            class="ellipsis"
            data-account-status
            role="status"
            :data-sync-level="
              ['retry', 'offline', 'limited'].includes(a.reception ?? '')
                ? 'warning'
                : syncing(a)
                  ? 'syncing'
                  : a.enabled && !a.simulated
                    ? a.linkError
                      ? 'warning'
                      : a.syncLevel
                    : undefined
            "
            :title="
              [accountStatus(a), linkWarning(a)].filter(Boolean).join(' · ')
            "
            ><CircleAlert
              v-if="
                a.enabled &&
                !a.simulated &&
                !syncing(a) &&
                (a.linkError ||
                  a.syncLevel === 'error' ||
                  a.syncLevel === 'warning' ||
                  (!a.oauth && a.hasCredential === false))
              "
              class="login-missing"
              aria-hidden="true"
            />{{ accountStatus(a)
            }}<span v-if="linkWarning(a)" class="link-warning">
              · {{ linkWarning(a) }}</span
            ></small
          >
        </div>
        <div class="bar account-actions">
          <button
            v-if="a.enabled && (canSync(a) || a.simulated)"
            class="sync-disclosure"
            :data-delivery-details="a.key"
            :aria-expanded="expandedKey === a.key"
            :aria-label="msg('ui.accounts.deliveryDetails') + ' · ' + a.email"
            @click="expandedKey = expandedKey === a.key ? '' : a.key"
          >
            {{
              expandedKey === a.key
                ? msg("ui.accounts.hideDetails")
                : msg("ui.accounts.details")
            }}<ChevronUp v-if="expandedKey === a.key" /><ChevronDown v-else />
          </button>
          <button
            v-if="canSync(a)"
            data-account-sync
            :disabled="waiting || syncing(a) || a.reception === 'limited'"
            :aria-busy="syncing(a)"
            :aria-label="msg('ui.accounts.syncThisAccount') + ' · ' + a.email"
            :title="
              a.reception === 'queued'
                ? msg('ui.accounts.queued')
                : a.reception === 'limited'
                  ? msg('ui.accounts.providerRateLimit2')
                  : syncing(a)
                    ? msg('ui.accounts.syncingThisAccount')
                    : msg('ui.accounts.syncThisAccount')
            "
            @click="syncAccount(a)"
          >
            <RefreshCw
              :class="{ spin: syncing(a) && a.reception !== 'queued' }"
            />
          </button>
          <button
            :class="{ active: a.enabled }"
            :disabled="waiting"
            data-account-toggle
            :title="
              a.enabled
                ? msg('ui.accounts.disableAccount')
                : msg('ui.accounts.enableAccount')
            "
            :aria-pressed="a.enabled"
            @click="act('toggle', a)"
          >
            <ToggleRight v-if="a.enabled" /><ToggleLeft v-else />{{
              a.enabled
                ? msg("ui.accounts.enabled2")
                : msg("ui.accounts.disabled")
            }}
          </button>
          <button :disabled="waiting" data-account-edit @click="edit(a)">
            <Pencil />{{ msg("ui.accounts.edit") }}
          </button>
          <details class="relative" data-account-menu>
            <summary
              :title="msg('ui.accounts.moreActions')"
              :aria-label="msg('ui.accounts.moreActions')"
            >
              <Ellipsis />
            </summary>
            <section class="popover links account-options" @click="closeMenu">
              <button :disabled="waiting" @click="linkTo(a)">
                <Link2 />{{ msg("ui.accounts.serverActions") }}
              </button>
              <button
                :disabled="waiting"
                data-renew-login
                @click="edit(a, true)"
              >
                <KeyRound />{{ msg("ui.accounts.signInAgain2") }}
              </button>
              <button
                v-if="a.oauth"
                :disabled="waiting"
                @click="act('verify', a)"
              >
                <Inbox />{{ msg("ui.accounts.verifyImapAccess") }}
              </button>
              <button
                v-if="a.oauth"
                :disabled="waiting"
                @click="act('verify', a, true)"
              >
                <Send />{{ msg("ui.accounts.verifySmtpAccess") }}
              </button>
              <button
                v-if="a.hasCredential || a.oauth"
                :disabled="waiting"
                @click="act('clear', a)"
              >
                <Unplug />{{ msg("ui.accounts.clearSavedCredentials") }}
              </button>
              <button
                class="danger"
                :disabled="waiting"
                @click="act('forget', a)"
              >
                <Trash2 />{{ msg("ui.accounts.removeAccount") }}
              </button>
            </section>
          </details>
        </div>
        <DeliveryDetails
          v-if="
            expandedKey === a.key && a.enabled && (canSync(a) || a.simulated)
          "
          :account="a"
          :busy="waiting || syncing(a)"
          @renew="edit(a, true)"
          @check="syncAccount(a)"
          @close="closeDetails(a.key)"
        />
        <SkippedMessages
          v-if="canSync(a) || (a.enabled && a.simulated && a.skippedCount)"
          :account="a"
          :busy="waiting || syncing(a) || a.reception === 'limited'"
        />
      </div>
    </div>
    <div v-else class="panel stack empty-account">
      <MailPlus aria-hidden="true" /><b>{{
        msg("ui.accounts.noAccountsAdded")
      }}</b>
      <small>{{ msg("ui.accounts.enterAnAddressOrChooseAProvider") }}</small>
    </div>
    <small v-if="prefs.accounts.length">{{
      msg("ui.accounts.selectAccountsAtTheBottomLeftClick")
    }}</small>
  </template>
  <template v-if="link">
    <div class="bar account-heading">
      <button
        data-close-links
        :aria-label="msg('ui.accounts.backToAccounts')"
        :disabled="waiting"
        @click="closeLinks"
      >
        <ChevronLeft />
      </button>
      <h2>{{ msg("ui.accounts.serverActions") }}</h2>
      <small class="grow ellipsis">{{ link.email }}</small>
      <button
        v-if="linkDirty"
        :disabled="waiting"
        data-undo-links
        @click="undoLinks"
      >
        <RotateCcw />{{ msg("ui.common.undo") }}
      </button>
      <button
        data-save-links
        class="primary"
        :disabled="waiting || !linkDirty"
        @click="linkSave"
      >
        <Save />{{ msg("ui.common.saveSettings") }}
      </button>
    </div>
    <label class="panel bar"
      ><RefreshCw /><span class="grow"
        >{{ msg("ui.accounts.syncChangesToServer")
        }}<small>{{
          msg("ui.accounts.changesAfterSavingAreVisibleOnOther")
        }}</small></span
      ><input
        type="checkbox"
        role="switch"
        data-link-master
        :disabled="waiting"
        v-model="link.link.enabled"
    /></label>
    <small
      class="bar budget-note"
      v-if="!link.enabled || link.hasCredential === false || link.simulated"
    >
      <ShieldCheck />{{
        !link.enabled
          ? msg("ui.accounts.disabledAccountYouCanSaveNowSign")
          : link.simulated
            ? msg("ui.accounts.sampleAccountsNeverSubmitChanges")
            : msg("ui.accounts.saveYourSettingsNowAndSignIn")
      }}
    </small>
    <div class="panel pref-rows link-rows">
      <div class="bar" v-for="([k, icon, name, hint], i) in ops" :key="k">
        <component :is="icon" /><span class="grow"
          >{{ name }}<small>{{ hint }}</small></span
        >
        <label v-if="link.link.enabled && link.link[k]"
          ><input
            type="checkbox"
            :aria-label="name + msg('ui.accounts.confirm')"
            :disabled="waiting"
            v-model="link.link.confirm[i]"
          />{{ msg("ui.accounts.askFirst") }}</label
        >
        <input
          :aria-label="name"
          role="switch"
          type="checkbox"
          :disabled="waiting || !link.link.enabled"
          :checked="link.link.enabled && link.link[k]"
          @change="link.link[k] = ($event.target as HTMLInputElement).checked"
        />
      </div>
    </div>
    <small>{{
      msg("ui.accounts.reviewChangesBeforeWritingToTheServer")
    }}</small>
  </template>
  <template v-if="editing">
    <fieldset v-if="picking" class="account-picker stack" :disabled="waiting">
      <form class="panel stack address-probe" @submit.prevent="identify">
        <label for="account-discovery"
          ><Mail aria-hidden="true" />{{ msg("ui.accounts.email") }}</label
        >
        <div class="bar">
          <input
            id="account-discovery"
            ref="address"
            type="email"
            :aria-label="msg('ui.accounts.email')"
            v-model.trim="form.email"
            placeholder="name@example.com"
            autocomplete="off"
          />
          <button class="primary" :disabled="!form.email">
            <Search />{{
              duplicate
                ? msg("ui.accounts.renewAccess")
                : known
                  ? msg("ui.accounts.continue")
                  : msg("ui.accounts.discover")
            }}
          </button>
        </div>
        <span v-if="duplicate">{{
          msg("ui.accounts.alreadyAddedRenewAccessToKeepYour")
        }}</span>
        <span v-else-if="known" class="bar"
          ><img :src="providerIcon(known.id)" width="20" height="20" alt="" />{{
            msg("ui.accounts.detected", { provider: known.name })
          }}</span
        >
        <span v-else-if="form.email.includes('@')">{{
          msg("ui.accounts.discoverySendsOnlyTheDomainToCloudflare")
        }}</span>
        <span v-else>{{
          msg("ui.accounts.enterAnEmailAddressOrChooseA")
        }}</span>
      </form>
      <template v-for="g in groups" :key="g.title">
        <div class="provider-group" v-if="g.providers.length">
          <span>{{ g.title }}</span>
          <div class="provider-grid">
            <button
              v-for="p in g.providers"
              :key="p.id"
              :data-provider="p.id"
              :class="{ 'suggested-provider': known?.id === p.id }"
              @click="pick(p.id)"
              class="outline"
            >
              <img :src="providerIcon(p.id)" alt="" width="28" height="28" />
              <span
                ><b>{{
                  p.id === "gmail"
                    ? "Google · Gmail"
                    : p.id === "outlook"
                      ? "Outlook / Hotmail"
                      : p.name
                }}</b>
                <small>{{ detail(p.id, p.oauth) }}</small></span
              >
            </button>
          </div>
        </div>
      </template>
      <AccountRoute
        class="panel"
        v-model:route="form.route"
        v-model:endpoint="form.proxyEndpoint"
      />
      <div class="bar wrap picker-help">
        <button @click="pick('custom')">
          <Pencil />{{ msg("ui.accounts.manualImapSmtp") }}
        </button>
        <small class="bar"
          ><LockKeyhole aria-hidden="true" />{{
            msg("ui.accounts.credentialsAreEncryptedLocally")
          }}</small
        >
      </div>
    </fieldset>
    <fieldset v-else class="stack account-editor" :disabled="waiting">
      <AccountRoute
        v-if="!application"
        class="panel"
        v-model:route="form.route"
        v-model:endpoint="form.proxyEndpoint"
      />
      <section class="panel stack login-fields">
        <label v-if="application"
          >{{ msg("ui.accounts.provider") }}
          <select
            :value="form.provider"
            @change="preset(($event.target as HTMLSelectElement).value)"
          >
            <option
              v-for="p in providers.filter((v) =>
                ['outlook', 'm365'].includes(v.id),
              )"
              :data-service="p.id"
              :value="p.id"
            >
              {{ p.name }}
            </option>
          </select>
        </label>
        <small v-if="application">{{
          msg("ui.accounts.templatesOnlyStoreTheClientIdAnd")
        }}</small>
        <small v-else-if="supportsGoogle && googleLogin">{{
          msg("ui.accounts.signInWithAGoogleDesktopApplication")
        }}</small>
        <small v-else-if="provider?.hint">{{ provider.hint }}</small>
        <label v-if="form.provider === 'custom'"
          >{{ msg("ui.accounts.mailboxIcon")
          }}<span class="bar">
            <MailBadge :account="form" :size="26" />
            <select
              v-model="form.icon.glyph"
              :aria-label="msg('ui.accounts.icon')"
            >
              <option
                v-for="(label, k) in {
                  initial: msg('ui.accounts.iconInitial'),
                  mail: msg('ui.accounts.iconMail'),
                  work: msg('ui.accounts.iconWork'),
                  home: msg('ui.accounts.iconHome'),
                  team: msg('ui.accounts.iconTeam'),
                  study: msg('ui.accounts.iconStudy'),
                  finance: msg('ui.accounts.iconFinance'),
                  support: msg('ui.accounts.iconSupport'),
                  code: msg('ui.accounts.iconCode'),
                  globe: msg('ui.accounts.iconGlobe'),
                }"
                :data-glyph="k"
                :data-tone="form.icon.tone"
                :data-initial="form.email.slice(0, 1)"
                :value="k"
              >
                {{ label }}
              </option>
            </select>
            <select
              v-model="form.icon.tone"
              :aria-label="msg('ui.accounts.iconColor')"
            >
              <option
                v-for="(label, k) in {
                  gray: msg('ui.accounts.iconGray'),
                  blue: msg('ui.accounts.iconBlue'),
                  indigo: msg('ui.accounts.iconIndigo'),
                  violet: msg('ui.accounts.iconViolet'),
                  pink: msg('ui.accounts.iconPink'),
                  red: msg('ui.accounts.iconRed'),
                  orange: msg('ui.accounts.iconOrange'),
                  green: msg('ui.accounts.iconGreen'),
                  teal: msg('ui.accounts.iconTeal'),
                  cyan: msg('ui.accounts.iconCyan'),
                }"
                :data-glyph="form.icon.glyph"
                :data-tone="k"
                :data-initial="form.email.slice(0, 1)"
                :value="k"
              >
                {{ label }}
              </option>
            </select>
          </span></label
        >
        <label v-if="!application" class="login-field"
          >{{
            browserLogin && !current
              ? msg("ui.accounts.emailOptional")
              : msg("ui.accounts.email")
          }}
          <input
            ref="address"
            type="email"
            v-model.trim="form.email"
            placeholder="name@example.com"
            autocomplete="off"
            @keydown.enter="
              confirmEnter($event) && !browserLogin && secretInput?.focus()
            "
          />
        </label>
        <div
          v-if="duplicate && !application"
          class="stack"
          data-existing-account
        >
          <b>{{ duplicate.email }} {{ msg("ui.accounts.alreadyExists") }}</b>
          <small>{{ msg("ui.accounts.signInAgainToKeepMailDrafts") }}</small>
          <div class="bar wrap">
            <button class="primary" data-renew-existing @click="renewDuplicate">
              <KeyRound />{{ msg("ui.accounts.renewAccess") }}
            </button>
            <button @click="resetAddress">
              <ChevronLeft />{{ msg("ui.accounts.useAnotherAddress") }}
            </button>
          </div>
        </div>
        <template v-else>
          <small v-if="changedServers" class="threshold">{{
            msg("ui.accounts.addressOrServersChangedSavingClearsThe")
          }}</small>
          <template v-if="!browserLogin && !application">
            <label class="login-field"
              >{{
                form.provider === "custom"
                  ? msg("ui.accounts.passwordCode")
                  : ["gmail", "icloud", "yahoo"].includes(form.provider)
                    ? msg("ui.accounts.appPassword")
                    : msg("ui.accounts.authorizationCode")
              }}
              <input
                ref="secretInput"
                type="password"
                autocomplete="new-password"
                v-model="form.secret"
                :placeholder="
                  stored && !changedServers
                    ? msg('ui.accounts.leaveBlankToReuseSavedCredentials')
                    : msg('ui.accounts.enterAppPassword')
                "
              />
            </label>
            <div class="bar wrap">
              <button
                v-if="provider?.help"
                @click="
                  call('destination', {
                    id: 'provider',
                    provider: form.provider,
                  })
                "
              >
                <ExternalLink />{{ msg("ui.accounts.getAnAppPassword") }}
              </button>
              <button data-paste-secret @click="pasteSecret">
                <KeyRound />{{ msg("ui.accounts.pasteCode") }}
              </button>
            </div>
          </template>
          <template v-if="browserLogin">
            <small v-if="!application && !oauthReady && !optionsOpen">{{
              microsoft
                ? msg("ui.accounts.enterAMicrosoftDesktopApplicationIdUnder")
                : msg("ui.accounts.enterYourGoogleDesktopClientIdAnd")
            }}</small>
            <small v-if="canReuse && !application">{{
              reuseOAuth
                ? msg(
                    "ui.accounts.reauthorizationUsesTheSavedApplicationExpandSettings",
                  )
                : msg(
                    "ui.accounts.theNewApplicationReplacesYourPreviousAuthorization",
                  )
            }}</small>
            <div v-if="!application" class="bar wrap">
              <button
                class="primary"
                ref="browserButton"
                :disabled="!oauthReady"
                @click="submit('browser')"
              >
                <KeyRound />{{
                  current?.oauth && unchangedAddress
                    ? msg("ui.accounts.reauthorize")
                    : microsoft
                      ? msg("ui.accounts.signInWithMicrosoft")
                      : msg("ui.accounts.signInWithGoogle")
                }}
              </button>
              <button
                class="outline"
                v-if="microsoft && !oauth?.blockDevice"
                :disabled="!oauthReady"
                @click="submit('device')"
              >
                {{ msg("ui.accounts.deviceCode") }}
              </button>
            </div>
            <small v-if="microsoft && oauth?.managed"
              >{{ msg("ui.accounts.managedByYourOrganization") }} ·
              {{ oauth.managed.id }} ·
              {{ tenantLabel(oauth.managed.tenant) }}</small
            >
            <details
              v-if="!microsoft || !oauth?.managed"
              :open="application || optionsOpen"
              @toggle="
                optionsOpen = ($event.currentTarget as HTMLDetailsElement).open
              "
            >
              <summary>{{ msg("ui.accounts.applicationSettings") }}</summary>
              <div class="stack">
                <label
                  >Client ID<input
                    v-model.trim="form.client"
                    :placeholder="
                      provider?.oauth
                        ? msg('ui.accounts.builtInApplication')
                        : msg('ui.accounts.desktopApplicationId')
                    "
                /></label>
                <label v-if="!microsoft"
                  >{{ msg("ui.accounts.clientSecret")
                  }}<input
                    type="password"
                    autocomplete="new-password"
                    v-model="form.clientSecret"
                /></label>
                <small v-if="!microsoft">{{
                  msg("ui.accounts.useOauthCredentialsFromAGoogleCloud")
                }}</small>
                <template v-else>
                  <label
                    >{{ msg("ui.accounts.tenant")
                    }}<select v-model="form.tenant">
                      <option value="">
                        {{ msg("ui.accounts.providerDefault") }}
                      </option>
                      <option value="personal">
                        {{ msg("ui.accounts.personal2") }}
                      </option>
                      <option value="organizations">
                        {{ msg("ui.accounts.organization") }}
                      </option>
                      <option value="common">
                        {{ msg("ui.accounts.common") }}
                      </option>
                      <option value="directory">
                        {{ msg("ui.accounts.directory2") }}
                      </option>
                    </select></label
                  >
                  <label v-if="form.tenant === 'directory'"
                    >Tenant ID<input v-model="form.directory"
                  /></label>
                  <div class="bar">
                    <button
                      data-remember-application
                      :disabled="!form.client || !oauthReady"
                      @click="template()"
                    >
                      <Save />{{ msg("ui.accounts.saveAsLocalTemplate") }}
                    </button>
                  </div>
                  <div
                    class="bar application-row"
                    v-for="v in oauth?.templates"
                    :key="v.id + tenantLabel(v.tenant)"
                  >
                    <div class="grow">
                      <div>{{ v.id }}</div>
                      <small>{{ tenantLabel(v.tenant) }}</small>
                    </div>
                    <button data-use-application @click="apply(v.id, v.tenant)">
                      <Check />{{ msg("ui.accounts.use") }}
                    </button>
                    <button
                      v-if="application"
                      data-forget-application
                      @click="template(v)"
                    >
                      <Trash2 />{{ msg("ui.accounts.forget") }}
                    </button>
                  </div>
                </template>
              </div>
            </details></template
          >
          <template v-if="!browserLogin && !application">
            <div v-if="form.provider !== 'custom'" class="bar server-summary">
              <span>{{ msg("ui.accounts.mailServers") }}</span>
              <small class="grow">{{ form.imap }}　·　{{ form.smtp }}</small>
              <button
                data-edit-servers
                :aria-expanded="advanced"
                @click="advanced = !advanced"
              >
                <ChevronUp v-if="advanced" /><ChevronDown v-else />{{
                  advanced
                    ? msg("ui.common.collapse")
                    : msg("ui.accounts.edit2")
                }}
              </button>
            </div>
            <template v-if="advanced">
              <label class="login-field"
                >{{ msg("ui.accounts.imap")
                }}<input
                  v-model.trim="form.imap"
                  placeholder="imap.example.com:993"
              /></label>
              <label class="login-field"
                >{{ msg("ui.accounts.smtp")
                }}<input
                  v-model.trim="form.smtp"
                  placeholder="smtp.example.com:465"
              /></label>
              <small>{{ msg("ui.accounts.tlsUses993And465SmtpOn") }}</small>
              <div class="bar wrap">
                <button
                  class="outline"
                  @click="probe('discover')"
                  :disabled="!form.email"
                >
                  <Search />{{ msg("ui.accounts.discoverSettings") }}
                </button>
                <button @click="probe('probe')">
                  <Inbox />{{ connectionTestLabel("IMAP") }}
                </button>
                <button @click="probe('probe', true)">
                  <Send />{{ connectionTestLabel("SMTP") }}
                </button>
              </div>
            </template>
            <small>{{
              msg("ui.accounts.saveConfigurationSkipsTestingAndSavesThe")
            }}</small>
          </template>
          <small v-if="microsoft && !application">{{
            msg("ui.accounts.signInToVerifyAndSyncLeave")
          }}</small>
          <template v-if="current?.oauth && !application">
            <small>{{
              msg("ui.accounts.checkPermissionsUsingTheSavedAccountAnd")
            }}</small>
            <div class="bar wrap">
              <button
                :disabled="editDirty"
                data-verify-imap
                @click="act('verify', current)"
              >
                <Inbox />{{ msg("ui.accounts.verifyImapAccess") }}
              </button>
              <button
                :disabled="editDirty"
                data-verify-smtp
                @click="act('verify', current, true)"
              >
                <Send />{{ msg("ui.accounts.verifySmtpAccess") }}
              </button>
            </div>
          </template>
        </template>
      </section>
      <div class="bar wrap login-actions" v-if="!duplicate">
        <button
          class="primary"
          v-if="!browserLogin && !application"
          @click="submit('connect')"
        >
          <CloudDownload />{{
            form.index != null
              ? msg("ui.common.verifyAndSave")
              : msg("ui.common.addAccount")
          }}
        </button>
        <button
          v-if="!application"
          :disabled="browserLogin && !form.email"
          @click="submit('local')"
        >
          <Save />{{ msg("ui.accounts.saveConfiguration") }}
        </button>
        <button
          v-if="supportsGoogle && !application"
          data-login-method
          @click="toggleGoogle"
        >
          <ShieldCheck />{{
            googleLogin
              ? msg("ui.accounts.useAppPassword")
              : provider?.oauth
                ? msg("ui.accounts.signInWithGoogle2")
                : msg("ui.accounts.configureGoogleSignIn")
          }}
        </button>
        <button @click="closeEditor"><X />{{ msg("ui.common.cancel") }}</button>
        <button
          v-if="current && stored"
          class="danger"
          :disabled="editDirty"
          data-clear-account
          @click="act('clear', current)"
        >
          <Unplug />{{ msg("ui.accounts.clearLocalCredentials") }}
        </button>
      </div>
      <small v-if="!browserLogin && !application">{{
        msg("ui.accounts.credentialsAreEncryptedOnThisDeviceLeave")
      }}</small>
    </fieldset></template
  >
  <div
    v-if="loginPending"
    class="panel bar wrap login-progress"
    data-login-progress
    ref="progress"
    role="status"
  >
    <div class="grow">
      <b v-if="deviceLogin && pulse.deviceCode">{{
        msg("login.device", { code: pulse.deviceCode })
      }}</b>
      <small>{{
        deviceLogin
          ? msg("ui.accounts.approveOnlyYourOwnSignInAnd")
          : msg("ui.accounts.finishSigningInThroughYourBrowser")
      }}</small>
    </div>
    <button data-reopen-login @click="call('reopenLogin')">
      <ExternalLink />{{
        deviceLogin
          ? msg("ui.accounts.openVerificationPage")
          : msg("ui.accounts.reopenBrowser")
      }}
    </button>
    <button data-cancel-login @click="call('cancelLogin')">
      <X />{{ msg("ui.accounts.cancelSignIn") }}
    </button>
  </div>
  <div v-else-if="waiting" class="banner bar" role="status">
    {{ msg("ui.common.connecting") }}
  </div>
  <small v-if="notice" role="status">{{ notice }}</small>
</template>

<style scoped>
.application-row {
  border-top: 1px solid var(--line);
  padding-top: 8px;
  overflow-wrap: anywhere;
}
.application-row button {
  flex: none;
}
.settings .account-list.pinned-results {
  flex: 0 1 auto;
  min-height: 76px;
}
.settings .account-list .account-row {
  min-height: 70px;
  flex-wrap: wrap;
  row-gap: 0;
  padding: 10px 2px;
  column-gap: 12px;
}
.account-row b,
.account-row small {
  display: block;
}
.account-row b {
  font-size: 14px;
  font-weight: 500;
  margin-bottom: 4px;
}
.account-row .sync-disclosure {
  color: var(--accent);
  font-size: var(--caption);
  gap: 3px;
}
.account-row .sync-disclosure svg {
  width: 14px;
}
.account-row .account-actions {
  flex: none;
  gap: 4px;
  max-width: 100%;
  flex-wrap: wrap;
}
.account-actions [data-account-toggle] {
  min-width: 74px;
}
.account-actions [data-account-edit] {
  min-width: 58px;
}
.account-actions > button {
  padding-inline: 5px;
}
.account-actions [data-account-sync] {
  color: var(--accent);
  width: 34px;
  height: 34px;
}
.account-row [data-sync-level="warning"],
.account-row [data-sync-level="error"] {
  white-space: normal;
  overflow-wrap: anywhere;
}
.account-actions summary {
  display: flex;
  justify-content: center;
  width: 34px;
  height: 34px;
  align-items: center;
}
.account-actions summary:before {
  display: none;
}
.account-actions summary svg {
  width: 16px;
  height: 16px;
}
.account-actions details[open] > summary {
  background: var(--hover);
}
.settings .account-options {
  width: max-content;
  min-width: 164px;
  padding: 5px;
  gap: 1px;
  z-index: 60;
  background: var(--page);
  color: var(--pageInk);
  overflow: auto;
}
.settings .account-options button {
  min-height: 28px;
  width: 100%;
  justify-content: flex-start;
}
@container (max-width: 460px) {
  .settings .account-list .account-row {
    padding: 8px 0;
    height: auto;
    gap: 6px;
    flex-wrap: wrap;
  }
  .account-row .grow {
    min-width: 96px;
  }
  .account-actions {
    margin-left: auto;
  }
}

.account-toolbar small {
  font-variant-numeric: tabular-nums;
}
.settings .account-search input {
  max-width: none;
  min-width: 0;
}
.account-search > svg,
.account-row.account-off b {
  color: var(--dim);
}
.account-row.account-off :deep(.mail-badge) {
  filter: grayscale(1);
}
.settings .account-row small .login-missing {
  display: inline-block;
  vertical-align: middle;
  color: var(--star);
  margin-right: 4px;
}
.settings .account-row [data-account-toggle] {
  min-height: 34px;
}
.search-empty {
  padding-block: 12px;
}
.empty-account {
  align-items: center;
  text-align: center;
  padding: 28px 16px;
  gap: 10px;
}
.empty-account > svg {
  width: 32px;
  height: 32px;
  color: var(--accent);
}
.empty-account b {
  font-size: 15px;
}
.empty-account small {
  max-width: 42ch;
  line-height: 1.6;
}
.settings .address-probe > label {
  display: flex;
  justify-content: flex-start;
  align-items: center;
  gap: 7px;
  font-weight: 600;
}
.address-probe > label svg {
  width: 16px;
  height: 16px;
  color: var(--accent);
}
.settings .address-probe input[type="email"],
.settings .address-probe > .bar > button {
  height: 34px;
}
.settings .account-picker .provider-group > span {
  font-weight: 600;
  color: var(--text);
}
.settings .provider-grid button {
  background: var(--list);
  border-color: var(--line);
  border-radius: 8px;
}
.settings .provider-grid button:hover {
  background: var(--hover);
  border-color: var(--edge);
}
.settings .provider-grid button.suggested-provider {
  background: var(--selected);
  border-color: var(--accent);
}
.settings .account-editor .login-field input {
  height: 34px;
}
.settings .login-fields {
  gap: 12px;
}
.settings .account-editor .login-actions {
  gap: 8px;
}
.login-progress .grow {
  min-width: min(210px, 100%);
  overflow-wrap: anywhere;
}
.login-progress b {
  display: block;
  font-variant-numeric: tabular-nums;
  user-select: text;
}
.account-row .link-warning {
  color: var(--star);
}
.account-row [data-sync-level="error"] {
  color: var(--error);
}
.account-row [data-sync-level="syncing"] {
  color: var(--accent);
}
</style>
