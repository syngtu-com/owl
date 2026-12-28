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
  t,
  initial,
  pulse,
  dismissError,
  connectionTestLabel,
  type Account,
} from "../../bridge";
const emit = defineEmits<{
  changed: [];
  dirty: [boolean];
  status: [string];
  help: [{ topic: string; provider?: string }];
}>();
const prefs = computed(() => initial.value!);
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
        ? t("定时收信 · 兼容模式", "Scheduled · Compatibility mode")
        : a.lastSuccess && a.syncLevel === "ok"
          ? t("收信正常，已转为定时检查", "Receiving mail on a schedule")
          : t("暂时定时检查", "Scheduled temporarily"),
    disabled: t("需要开启 IMAP", "Enable IMAP"),
    offline: t("等待网络恢复", "Waiting for network"),
    limited:
      t("服务商限制访问", "Provider rate limit") +
      (a.nextCheck ? " · " + next + t(" 重试", " retry") : ""),
    live: t("实时接收中", "Live"),
    connecting: t("正在连接", "Connecting"),
    poll: t("自动检查", "Adaptive checks"),
    fixed: a.deliveryMode
      ? modeTitle(a.deliveryMode)
      : t("定时检查", "Scheduled"),
    waiting: t(
      "正在等待新邮件，已临时加快检查",
      "Temporarily checking more often",
    ),
    manual: t("手动同步", "Manual"),
    paused: t("已暂停自动收信", "Automatic checks paused"),
    login: t("需要重新登录", "Sign in again"),
    retry:
      t("暂时无法收信", "Check failed") +
      (a.nextCheck
        ? " · " + next + t(" 自动重试", " retry")
        : t(" · 稍后重试", " · Retrying soon")),
  };
  if (
    ["disabled", "login", "offline", "limited", "retry"].includes(a.reception)
  )
    return [
      labels[a.reception],
      a.lastSuccess
        ? t("上次成功 ", "Last check ") + deliveryTime(a.lastSuccess)
        : "",
      a.linkError,
    ]
      .filter(Boolean)
      .join(" · ");
  return [labels[a.reception], result].filter(Boolean).join(" · ");
}
// 独立保留联动错误和收件跳过原因。
function lastResult(a: Account) {
  if (a.recovering)
    return t("正在补同步 1 封邮件…", "Syncing one skipped message…");
  if (a.reception === "queued") return t("等待同步", "Queued");
  if (syncing(a)) return t("正在同步此邮箱…", "Syncing this account…");
  const hint = !a.enabled
    ? t("已停用 · 不参与收发", "Disabled · No mail activity")
    : a.simulated
      ? t(
          "开发模拟 · 图片离线加载，发送仅写入本机",
          "Offline sample · Local delivery only",
        )
      : a.linkError
        ? [t("联动异常 · ", "Link error · ") + a.linkError, a.syncStatus]
            .filter(Boolean)
            .join(" · ")
        : a.syncLevel === "syncing"
          ? t("正在同步…", "Syncing…")
          : a.syncStatus
            ? a.syncStatus
            : a.oauth
              ? t(
                  "OAuth 已授权 · 等待同步",
                  "OAuth authorized · Waiting for sync",
                )
              : a.hasCredential
                ? t(
                    "授权码已保存 · 等待同步",
                    "App password saved · Waiting for sync",
                  )
                : a.hasCredential === false
                  ? t(
                      "尚未登录 · 仅离线浏览",
                      "Not signed in · Local mail only",
                    )
                  : (prefs.value.providers.find((p) => p.id === a.provider)
                      ?.name ?? "");
  return (a.link?.enabled ? t("联动开启 · ", "Linked · ") : "") + hint;
}
function closeMenu(event: MouseEvent) {
  const menu = (event.currentTarget as HTMLElement).closest("details");
  if (menu && (event.target as Element).closest("button")) menu.open = false;
}
function configure() {
  edit();
  picking.value = false;
  preset(
    prefs.value.providers.find((v) => v.id === "outlook")?.id ?? form.provider,
  );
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
  prefs.value.providers.find((v) => v.id === form.provider),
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
  const p = prefs.value.providers.find((v) => v.id === id);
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
  return prefs.value.providers.find((p) => p.domains?.includes(domain));
});
const groups = computed(() =>
  [
    {
      title: t("常用邮箱", "Popular accounts"),
      ids: ["gmail", "outlook", "icloud", "qq", "163", "126", "yeah", "yahoo"],
    },
    {
      title: t("企业邮箱", "Business accounts"),
      ids: ["m365", "tencent", "aliyun", "feishu"],
    },
  ].map((g) => ({
    ...g,
    providers: g.ids.flatMap((id) =>
      prefs.value.providers.filter((p) => p.id === id),
    ),
  })),
);
function detail(id: string, oauth: boolean | null) {
  if (id === "m365" || id === "outlook") {
    if (!oauth && !oauthManaged())
      return t("需配置应用 ID", "Client ID required");
    return id === "m365"
      ? t("工作或学校 · 一键登录", "Work or school · Sign in")
      : t("个人账号 · 一键登录", "Personal · Sign in");
  }
  if (id === "qq") return t("含 Foxmail", "Includes Foxmail");
  if (id === "gmail" && oauth) return t("浏览器授权", "Browser sign-in");
  return ["icloud", "gmail", "yahoo"].includes(id)
    ? t("应用专用密码", "App password")
    : t("客户端授权码", "Authorization code");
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
    notice.value = t("请填写邮箱地址", "Enter an email address");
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
      notice.value = t(
        "请填写授权码或使用浏览器登录",
        "Enter an app password or sign in with your browser",
      );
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
    if (disposed || e === "已取消登录" || e === "操作已取消") return;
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
    return t("租户 ", "Directory ") + tenant.Directory;
  if (tenant === "Organizations") return t("仅组织", "Organizations");
  if (tenant === "Personal") return t("仅个人", "Personal");
  return t("个人和组织", "Personal and organization");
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
      ? t(
          "已移除模板，现有邮箱授权保留",
          "Template removed. Authorizations remain.",
        )
      : t("已保存本机模板", "Local template saved");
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
const link = ref<Account>();
// 顺序与 Rust LinkSettings.confirm 保持一致，关闭总开关时保留各操作的选择。
const ops = [
  [
    "star",
    Star,
    t("星标", "Star"),
    t("添加或取消星标。", "Add or remove a star."),
  ],
  [
    "seen",
    Mail,
    t("已读状态", "Read status"),
    t(
      "包括打开邮件时自动标为已读，以及手动切换已读和未读。",
      "Includes both automatic and manual changes.",
    ),
  ],
  [
    "archive",
    Archive,
    t("归档", "Archive"),
    t(
      "归档到服务商的归档文件夹，取消时移回收件箱。",
      "Archive on the server or return to inbox.",
    ),
  ],
  [
    "junk",
    MailWarning,
    t("垃圾邮件", "Junk"),
    t("移入服务商垃圾邮件文件夹或移回收件箱。", "Move between junk and inbox."),
  ],
  [
    "trash",
    Trash2,
    t("删除与恢复", "Delete and restore"),
    t(
      "移入已删除文件夹，恢复时移回原位置。服务商可能定期清空已删除邮件。",
      "Restore from trash before your provider empties it.",
    ),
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
  link.value = structuredClone(a);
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
      notice.value = t(
        "联动设置已变化，请返回后重新打开",
        "Link settings changed. Go back and reopen this account.",
      );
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
    } else notice.value = t("连接正常", "Connected");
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
      notice.value = t(
        "请在授权码输入框中使用系统粘贴快捷键。",
        "Use the system paste shortcut in the password field.",
      );
    return;
  }
  if (disposed || waiting.value || input !== secretInput.value) return;
  if (form.provider !== "custom") value = value.trim();
  if (!value || /[\u0000-\u001f\u007f-\u009f]/u.test(value)) {
    notice.value = t("请复制单行授权码", "Copy a single-line app password");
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
            topic: "添加邮箱",
            provider: picking.value ? undefined : provider.value?.id,
          }
        : { topic: "邮箱管理" },
    );
    dismissError();
    emit(
      "status",
      editing.value && !picking.value && provider.value && !application.value
        ? provider.value.name +
            t(" · 已填入收发服务器", " · Servers configured")
        : "",
    );
  },
  { flush: "post" },
);
</script>
<template>
  <div v-if="editing" class="bar account-heading">
    <button :aria-label="t('返回', 'Back')" :disabled="waiting" @click="back">
      <ChevronLeft />
    </button>
    <h2>
      {{
        application
          ? t("Microsoft 应用配置", "Microsoft app settings")
          : form.index == null
            ? t("添加邮箱", "Add account")
            : t("编辑邮箱", "Edit account")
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
        <ChevronDown />{{ t("更换", "Change") }}
      </button>
    </template>
  </div>
  <div v-else-if="!link" class="bar wrap account-toolbar">
    <h2>{{ t("邮箱管理", "Accounts") }}</h2>
    <small class="grow"
      >{{ prefs.accounts.filter((v) => v.enabled).length }} /
      {{ prefs.accounts.length }} {{ t("已启用", "enabled") }}</small
    >
    <template v-if="!editing"
      ><button :disabled="waiting" @click="configure">
        <KeyRound />{{ t("应用配置", "App settings") }}</button
      ><button class="primary" :disabled="waiting" @click="edit()">
        <Plus />{{ t("添加邮箱", "Add account") }}
      </button></template
    >
  </div>
  <template v-if="!editing && !link">
    <DeliverySettings />
    <small v-if="allSimulated">{{
      t(
        "当前启用的都是离线模拟邮箱，仅使用本地邮件，不连接邮箱服务器或向外投递。",
        "All enabled accounts use local sample mail. No server connection or external delivery.",
      )
    }}</small>
    <div v-if="searchable" class="bar account-search">
      <Search aria-hidden="true" /><input
        type="search"
        class="grow"
        v-model="accountQuery"
        :placeholder="t('筛选邮箱地址', 'Filter by email address')"
        :aria-label="t('筛选邮箱地址', 'Filter by email address')"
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
      :aria-label="t('邮箱列表', 'Account list')"
      tabindex="0"
    >
      <div class="bar search-empty" v-if="!visibleAccounts.length">
        <small class="grow">{{
          t("没有匹配的邮箱", "No matching accounts")
        }}</small><button @click="accountQuery = ''">
          <X />{{ t("清除筛选", "Clear filter") }}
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
            :title="accountStatus(a)"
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
            />{{ accountStatus(a) }}</small
          >
        </div>
        <div class="bar account-actions">
          <button
            v-if="a.enabled && (canSync(a) || a.simulated)"
            class="sync-disclosure"
            :data-delivery-details="a.key"
            :aria-expanded="expandedKey === a.key"
            :aria-label="t('同步详情', 'Delivery details') + ' · ' + a.email"
            @click="expandedKey = expandedKey === a.key ? '' : a.key"
          >
            {{
              expandedKey === a.key
                ? t("收起详情", "Hide details")
                : t("同步详情", "Details")
            }}<ChevronUp v-if="expandedKey === a.key" /><ChevronDown v-else />
          </button>
          <button
            v-if="canSync(a)"
            data-account-sync
            :disabled="waiting || syncing(a) || a.reception === 'limited'"
            :aria-busy="syncing(a)"
            :aria-label="t('同步此邮箱', 'Sync this account') + ' · ' + a.email"
            :title="
              a.reception === 'queued'
                ? t('等待同步', 'Queued')
                : a.reception === 'limited'
                  ? t('服务商限制访问，请稍后重试', 'Provider rate limit')
                  : syncing(a)
                    ? t('正在同步此邮箱…', 'Syncing this account…')
                    : t('同步此邮箱', 'Sync this account')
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
                ? t('停用邮箱', 'Disable account')
                : t('启用邮箱', 'Enable account')
            "
            :aria-pressed="a.enabled"
            @click="act('toggle', a)"
          >
            <ToggleRight v-if="a.enabled" /><ToggleLeft v-else />{{
              a.enabled ? t("已启用", "Enabled") : t("已停用", "Disabled")
            }}
          </button>
          <button :disabled="waiting" data-account-edit @click="edit(a)">
            <Pencil />{{ t("编辑", "Edit") }}
          </button>
          <details class="relative" data-account-menu>
            <summary
              :title="t('更多邮箱操作', 'More actions')"
              :aria-label="t('更多邮箱操作', 'More actions')"
            >
              <Ellipsis />
            </summary>
            <section class="popover links account-options" @click="closeMenu">
              <button :disabled="waiting" @click="linkTo(a)">
                <Link2 />{{ t("操作联动", "Server actions") }}
              </button>
              <button
                :disabled="waiting"
                data-renew-login
                @click="edit(a, true)"
              >
                <KeyRound />{{ t("重新登录", "Sign in again") }}
              </button>
              <button
                v-if="a.oauth"
                :disabled="waiting"
                @click="act('verify', a)"
              >
                <Inbox />{{ t("验证 IMAP 权限", "Verify IMAP access") }}
              </button>
              <button
                v-if="a.oauth"
                :disabled="waiting"
                @click="act('verify', a, true)"
              >
                <Send />{{ t("验证 SMTP 权限", "Verify SMTP access") }}
              </button>
              <button
                v-if="a.hasCredential || a.oauth"
                :disabled="waiting"
                @click="act('clear', a)"
              >
                <Unplug />{{ t("清除本机登录凭据", "Clear saved credentials") }}
              </button>
              <button
                class="danger"
                :disabled="waiting"
                @click="act('forget', a)"
              >
                <Trash2 />{{ t("移除邮箱…", "Remove account…") }}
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
        t("还没有添加个人邮箱", "No accounts added")
      }}</b>
      <small>{{
        t(
          "输入邮箱地址自动识别，或选择服务商。企业邮箱可以按域名查找配置。",
          "Enter an address or choose a provider. Business mail can be discovered by domain.",
        )
      }}</small>
    </div>
    <small v-if="prefs.accounts.length">{{
      t(
        "左下角可勾选多个邮箱，点击邮箱地址可单独查看。写信时可选择任一已启用的邮箱，回复默认使用收到邮件的邮箱。",
        "Select accounts at the bottom left. Click an address to view it alone. Replies default to the receiving account.",
      )
    }}</small>
  </template>
  <template v-if="link">
    <div class="bar account-heading">
      <button
        data-close-links
        :aria-label="t('返回邮箱管理', 'Back to accounts')"
        :disabled="waiting"
        @click="closeLinks"
      >
        <ChevronLeft />
      </button>
      <h2>{{ t("操作联动", "Server actions") }}</h2>
      <small class="grow ellipsis">{{ link.email }}</small>
      <button
        v-if="linkDirty"
        :disabled="waiting"
        data-undo-links
        @click="undoLinks"
      >
        <RotateCcw />{{ t("撤销更改", "Undo") }}
      </button>
      <button
        data-save-links
        class="primary"
        :disabled="waiting || !linkDirty"
        @click="linkSave"
      >
        <Save />{{ t("保存设置", "Save settings") }}
      </button>
    </div>
    <label class="panel bar"
      ><RefreshCw /><span class="grow"
        >{{ t("同步本地操作到邮箱服务商", "Sync changes to server")
        }}<small>{{
          t(
            "仅对保存后在 Owl 中进行的操作生效，其他设备也能看到这些变更。",
            "Changes after saving are visible on other devices.",
          )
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
          ? t(
              "此邮箱已停用。可先保存设置，启用邮箱并登录后开始联动。",
              "Disabled account. You can save now. Sign in and enable the account to start linking.",
            )
          : link.simulated
            ? t(
                "离线模拟邮箱不会向外提交操作。",
                "Sample accounts never submit changes.",
              )
            : t(
                "尚未保存登录凭据。可先保存设置，登录后开始联动。",
                "Save your settings now and sign in later to start linking.",
              )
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
            :aria-label="name + t(' · 手动需确认', ' · Confirm')"
            :disabled="waiting"
            v-model="link.link.confirm[i]"
          />{{ t("手动需确认", "Ask first") }}</label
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
      t(
        "勾选「手动需确认」后先在本机生效，批准后再写回。AI 加星和垃圾邮件过滤还需单独授权。关闭联动会取消未提交的操作。",
        "Review changes before writing to the server. AI actions require separate permission. Turning sync off cancels pending writes.",
      )
    }}</small>
  </template>
  <template v-if="editing">
    <fieldset v-if="picking" class="account-picker stack" :disabled="waiting">
      <form class="panel stack address-probe" @submit.prevent="identify">
        <label for="account-discovery"
          ><Mail aria-hidden="true" />{{ t("邮箱地址", "Email") }}</label
        >
        <div class="bar">
          <input
            id="account-discovery"
            ref="address"
            type="email"
            :aria-label="t('邮箱地址', 'Email')"
            v-model.trim="form.email"
            placeholder="name@example.com"
            autocomplete="off"
          />
          <button class="primary" :disabled="!form.email">
            <Search />{{
              duplicate
                ? t("更新授权", "Renew access")
                : known
                  ? t("继续", "Continue")
                  : t("查找配置", "Discover")
            }}
          </button>
        </div>
        <span v-if="duplicate">{{
          t(
            "该邮箱已添加，可更新原账号的授权并保留本地数据。",
            "Already added. Renew access to keep your local data.",
          )
        }}</span>
        <span v-else-if="known" class="bar"
          ><img :src="providerIcon(known.id)" width="20" height="20" alt="" />{{
            t(
              "已识别为 " + known.name + "，收发设置将自动填入。",
              "Detected " + known.name + ". Server settings will be filled in.",
            )
          }}</span
        >
        <span v-else-if="form.email.includes('@')">{{
          t(
            "查找企业配置时仅向 Cloudflare DNS 和 Thunderbird 查询域名，不发送完整地址或密码。",
            "Discovery sends only the domain to Cloudflare DNS and Thunderbird.",
          )
        }}</span>
        <span v-else>{{
          t(
            "输入邮箱地址自动识别，或在下方选择服务商。",
            "Enter an email address or choose a provider below.",
          )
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
          <Pencil />{{ t("手动配置 IMAP / SMTP", "Manual IMAP / SMTP") }}
        </button>
        <small class="bar"
          ><LockKeyhole aria-hidden="true" />{{
            t(
              "授权码和刷新令牌仅在本机加密保存。",
              "Credentials are encrypted locally.",
            )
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
          >{{ t("服务商", "Provider") }}
          <select
            :value="form.provider"
            @change="preset(($event.target as HTMLSelectElement).value)"
          >
            <option
              v-for="p in prefs.providers.filter((v) =>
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
          t(
            "本机模板仅保存客户端 ID 和登录范围。移除模板会保留所有邮箱及授权。",
            "Templates only store the client ID and sign-in scope. Removing one keeps accounts and authorizations.",
          )
        }}</small>
        <small v-else-if="supportsGoogle && googleLogin">{{
          t(
            "使用 Google 桌面应用授权，验证后同步邮箱。",
            "Sign in with a Google desktop application to verify and sync.",
          )
        }}</small>
        <small v-else-if="provider?.hint">{{ provider.hint }}</small>
        <label v-if="form.provider === 'custom'"
          >{{ t("邮箱图标", "Mailbox icon")
          }}<span class="bar">
            <MailBadge :account="form" :size="26" />
            <select v-model="form.icon.glyph" :aria-label="t('图案', 'Icon')">
              <option
                v-for="(label, k) in {
                  initial: '首字母',
                  mail: '信封',
                  work: '工作',
                  home: '家庭',
                  team: '团队',
                  study: '学习',
                  finance: '财务',
                  support: '客服',
                  code: '开发',
                  globe: '国际',
                }"
                :data-glyph="k"
                :data-tone="form.icon.tone"
                :data-initial="form.email.slice(0, 1)"
                :value="k"
              >
                {{ t(label, k) }}
              </option>
            </select>
            <select
              v-model="form.icon.tone"
              :aria-label="t('图标颜色', 'Icon color')"
            >
              <option
                v-for="(label, k) in {
                  gray: '石墨灰',
                  blue: '蓝色',
                  indigo: '靛蓝',
                  violet: '紫色',
                  pink: '玫红',
                  red: '红色',
                  orange: '橙色',
                  green: '绿色',
                  teal: '青绿',
                  cyan: '湖蓝',
                }"
                :data-glyph="form.icon.glyph"
                :data-tone="k"
                :data-initial="form.email.slice(0, 1)"
                :value="k"
              >
                {{ t(label, k) }}
              </option>
            </select>
          </span></label
        >
        <label v-if="!application" class="login-field"
          >{{
            browserLogin && !current
              ? t("邮箱地址（可选）", "Email (optional)")
              : t("邮箱地址", "Email")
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
          <b>{{ duplicate.email }} {{ t("已添加", "already exists") }}</b>
          <small>{{
            t(
              "可在原邮箱上重新登录。邮件、草稿、规则和代理选择将保留。",
              "Sign in again to keep mail, drafts, rules and proxy settings.",
            )
          }}</small>
          <div class="bar wrap">
            <button class="primary" data-renew-existing @click="renewDuplicate">
              <KeyRound />{{ t("更新授权", "Renew access") }}
            </button>
            <button @click="resetAddress">
              <ChevronLeft />{{ t("换个地址", "Use another address") }}
            </button>
          </div>
        </div>
        <template v-else>
          <small v-if="changedServers" class="threshold">{{
            t(
              "已修改邮箱地址或服务器。保存后原登录凭据和操作联动设置将被清除。",
              "Address or servers changed. Saving clears the old credentials and action links.",
            )
          }}</small>
          <template v-if="!browserLogin && !application">
            <label class="login-field"
              >{{
                form.provider === "custom"
                  ? t("密码 / 授权码", "Password / code")
                  : ["gmail", "icloud", "yahoo"].includes(form.provider)
                    ? t("应用专用密码", "App password")
                    : t("客户端授权码", "Authorization code")
              }}
              <input
                ref="secretInput"
                type="password"
                autocomplete="new-password"
                v-model="form.secret"
                :placeholder="
                  stored && !changedServers
                    ? t(
                        '留空沿用已保存的登录凭据',
                        'Leave blank to reuse saved credentials',
                      )
                    : t('请输入客户端授权码', 'Enter app password')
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
                <ExternalLink />{{
                  t("前往官网获取授权码", "Get an app password")
                }}
              </button>
              <button data-paste-secret @click="pasteSecret">
                <KeyRound />{{ t("粘贴授权码", "Paste code") }}
              </button>
            </div>
          </template>
          <template v-if="browserLogin">
            <small v-if="!application && !oauthReady && !optionsOpen">{{
              microsoft
                ? t(
                    "请在「应用配置」中填写 Microsoft 桌面应用 ID。",
                    "Enter a Microsoft desktop application ID under Application settings.",
                  )
                : t(
                    "请在「应用配置」中填写 Google 桌面应用的客户端 ID 与密钥。",
                    "Enter your Google desktop client ID and secret under Application settings.",
                  )
            }}</small>
            <small v-if="canReuse && !application">{{
              reuseOAuth
                ? t(
                    "已保存授权 · 重新授权沿用原应用，展开配置可更换。",
                    "Reauthorization uses the saved application. Expand settings to change it.",
                  )
                : t(
                    "重新授权将使用下方配置，验证成功后替换原授权。",
                    "The new application replaces your previous authorization after verification.",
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
                    ? t("重新授权", "Reauthorize")
                    : microsoft
                      ? t("使用 Microsoft 登录", "Sign in with Microsoft")
                      : t("使用 Google 登录", "Sign in with Google")
                }}
              </button>
              <button
                class="outline"
                v-if="microsoft && !oauth?.blockDevice"
                :disabled="!oauthReady"
                @click="submit('device')"
              >
                {{ t("设备码登录", "Device code") }}
              </button>
            </div>
            <small v-if="microsoft && oauth?.managed"
              >{{ t("由组织管理", "Managed by your organization") }} ·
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
              <summary>{{ t("应用配置", "Application settings") }}</summary>
              <div class="stack">
                <label
                  >Client ID<input
                    v-model.trim="form.client"
                    :placeholder="
                      provider?.oauth
                        ? t('默认应用', 'Built-in application')
                        : t('填写桌面应用 ID', 'Desktop application ID')
                    "
                /></label>
                <label v-if="!microsoft"
                  >{{ t("客户端密钥", "Client secret")
                  }}<input
                    type="password"
                    autocomplete="new-password"
                    v-model="form.clientSecret"
                /></label>
                <small v-if="!microsoft">{{
                  t(
                    "使用 Google Cloud 桌面应用的 OAuth 凭据。请勿填写邮箱密码或 Web 应用密钥。",
                    "Use OAuth credentials from a Google Cloud desktop app. Never enter a mail password or web app secret.",
                  )
                }}</small>
                <template v-else>
                  <label
                    >{{ t("登录范围", "Tenant")
                    }}<select v-model="form.tenant">
                      <option value="">
                        {{ t("根据邮箱类型", "Provider default") }}
                      </option>
                      <option value="personal">
                        {{ t("个人账户", "Personal") }}
                      </option>
                      <option value="organizations">
                        {{ t("工作或学校", "Organization") }}
                      </option>
                      <option value="common">
                        {{ t("两者均可", "Common") }}
                      </option>
                      <option value="directory">
                        {{ t("指定目录", "Directory") }}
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
                      <Save />{{
                        t("保存为本机模板", "Save as local template")
                      }}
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
                      <Check />{{ t("填入", "Use") }}
                    </button>
                    <button
                      v-if="application"
                      data-forget-application
                      @click="template(v)"
                    >
                      <Trash2 />{{ t("移除模板", "Forget") }}
                    </button>
                  </div>
                </template>
              </div>
            </details></template
          >
          <template v-if="!browserLogin && !application">
            <div v-if="form.provider !== 'custom'" class="bar server-summary">
              <span>{{ t("收发服务器", "Mail servers") }}</span>
              <small class="grow">{{ form.imap }}　·　{{ form.smtp }}</small>
              <button
                data-edit-servers
                :aria-expanded="advanced"
                @click="advanced = !advanced"
              >
                <ChevronUp v-if="advanced" /><ChevronDown v-else />{{
                  advanced ? t("收起", "Collapse") : t("修改", "Edit")
                }}
              </button>
            </div>
            <template v-if="advanced">
              <label class="login-field"
                >{{ t("IMAP 收件", "IMAP")
                }}<input
                  v-model.trim="form.imap"
                  placeholder="imap.example.com:993"
              /></label>
              <label class="login-field"
                >{{ t("SMTP 发件", "SMTP")
                }}<input
                  v-model.trim="form.smtp"
                  placeholder="smtp.example.com:465"
              /></label>
              <small>{{
                t(
                  "默认使用 TLS 端口 993 和 465。SMTP 端口 587 使用 STARTTLS。测试连接不会登录或收发邮件。",
                  "TLS uses 993 and 465. SMTP on port 587 uses STARTTLS. Connection tests never sign in or send or receive mail.",
                )
              }}</small>
              <div class="bar wrap">
                <button
                  class="outline"
                  @click="probe('discover')"
                  :disabled="!form.email"
                >
                  <Search />{{ t("查找配置", "Discover settings") }}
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
              t(
                "「仅保存配置」将跳过连接验证，已填写的授权码也会保存。切换服务商会清空本次输入的授权码。",
                "Save configuration skips testing and saves the entered password. Switching providers clears unsaved credentials.",
              )
            }}</small>
          </template>
          <small v-if="microsoft && !application">{{
            t(
              "登录后自动验证并同步邮箱。邮箱地址留空时请求基本资料以填入地址。",
              "Sign in to verify and sync. Leave the email blank to use your Microsoft profile.",
            )
          }}</small>
          <template v-if="current?.oauth && !application">
            <small>{{
              t(
                "检查已保存邮箱及代理的权限，不下载正文或发送邮件。",
                "Check permissions using the saved account and proxy. No message bodies are fetched and no mail is sent.",
              )
            }}</small>
            <div class="bar wrap">
              <button
                :disabled="editDirty"
                data-verify-imap
                @click="act('verify', current)"
              >
                <Inbox />{{ t("验证 IMAP 权限", "Verify IMAP access") }}
              </button>
              <button
                :disabled="editDirty"
                data-verify-smtp
                @click="act('verify', current, true)"
              >
                <Send />{{ t("验证 SMTP 权限", "Verify SMTP access") }}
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
              ? t("验证并保存", "Verify and save")
              : t("添加邮箱", "Add account")
          }}
        </button>
        <button
          v-if="!application"
          :disabled="browserLogin && !form.email"
          @click="submit('local')"
        >
          <Save />{{ t("仅保存配置", "Save configuration") }}
        </button>
        <button
          v-if="supportsGoogle && !application"
          data-login-method
          @click="toggleGoogle"
        >
          <ShieldCheck />{{
            googleLogin
              ? t("使用应用专用密码", "Use app password")
              : provider?.oauth
                ? t("改用 Google 登录", "Sign in with Google")
                : t("配置 Google 授权", "Configure Google sign-in")
          }}
        </button>
        <button @click="closeEditor"><X />{{ t("取消", "Cancel") }}</button>
        <button
          v-if="current && stored"
          class="danger"
          :disabled="editDirty"
          data-clear-account
          @click="act('clear', current)"
        >
          <Unplug />{{ t("清除本机登录凭据", "Clear local credentials") }}
        </button>
      </div>
      <small v-if="!browserLogin && !application">{{
        t(
          "授权码在本机加密保存。邮箱和服务器不变时，留空沿用原码。更改地址或服务器后保存会清除旧码。详见「凭据安全」。",
          "Credentials are encrypted on this device. Leave blank to reuse them for unchanged addresses and servers. Changing either clears the old password.",
        )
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
      <b
        v-if="deviceLogin && pulse.status?.startsWith('请在微软页面输入设备码')"
        >{{ pulse.status }}</b
      >
      <small>{{
        deviceLogin
          ? t(
              "请只确认自己发起的登录，不要分享短码。",
              "Approve only your own sign-in and never share the code.",
            )
          : t(
              "请在浏览器中完成授权。",
              "Finish signing in through your browser.",
            )
      }}</small>
    </div>
    <button data-reopen-login @click="call('reopenLogin')">
      <ExternalLink />{{
        deviceLogin
          ? t("打开验证页", "Open verification page")
          : t("重新打开浏览器", "Reopen browser")
      }}
    </button>
    <button data-cancel-login @click="call('cancelLogin')">
      <X />{{ t("取消登录", "Cancel sign-in") }}
    </button>
  </div>
  <div v-else-if="waiting" class="banner bar" role="status">
    {{ t("正在连接…", "Connecting…") }}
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
.account-row [data-sync-level="warning"] {
  color: var(--star);
}
.account-row [data-sync-level="error"] {
  color: var(--error);
}
.account-row [data-sync-level="syncing"] {
  color: var(--accent);
}
</style>
