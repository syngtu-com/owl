// 生产资源的双引擎界面回归，模拟宿主不打开真实邮箱。@author Andersen
import { test } from "node:test";
import {
  checkMailNavigation,
  checkMatrixNavigation,
  checkHistoryNavigation,
} from "./checks/navigation.mjs";
import { checkAssistantSwitch } from "./checks/assistant-switch.mjs";
import { checkLanguage, checkGuideLanguage } from "./checks/language.mjs";
import { checkUpdate } from "./checks/update.mjs";
import { checkJunk } from "./checks/junk.mjs";
import { checkMailSort } from "./checks/mail-sort.mjs";
import { checkDisplayScales } from "./checks/display-scales.mjs";
import { checkViewportShell } from "./checks/viewport-shell.mjs";
import { checkDesktopInput } from "./checks/desktop-input.mjs";
import {
  checkReaderData,
  checkReaderTranslations,
} from "./checks/reader-data.mjs";
import { checkProtection } from "./checks/protection.mjs";
import { checkPopulated } from "./checks/populated.mjs";
import { checkAccounts } from "./checks/accounts.mjs";
import { checkSettings, checkSwitchGeometry } from "./checks/settings.mjs";
import assert from "node:assert/strict";
import { checkMailFrame } from "./checks/mail-layout.mjs";
import { readFile } from "node:fs/promises";
import { chromium, webkit } from "@playwright/test";
import { preview } from "vite";
const settings = JSON.parse(
  await readFile("../crates/owl-tauri/tauri.conf.json", "utf8"),
);
import { palettes } from "../gallery/palettes.mjs";
for (const engine of [chromium, webkit])
  test(engine.name() + " · 阅读隔离、虚拟列表、设置与草稿", async (ctx) => {
    const server = await preview({
      preview: {
        host: "127.0.0.1",
        port: 0,
        headers: { "Content-Security-Policy": settings.app.security.csp },
      },
    });
    ctx.after(() => server.close());
    const browser = await engine.launch({
      executablePath: process.env["OWL_" + engine.name().toUpperCase()],
    });
    ctx.after(() => browser.close());
    const page = await browser.newPage({
      viewport: { width: 1320, height: 820 },
    });
    page.setDefaultTimeout(4500);
    const bad = [];
    page.on("pageerror", (e) => bad.push(e.message));
    await page.route("**/*", (route) => {
      if (new URL(route.request().url()).hostname === "127.0.0.1")
        return route.continue();
      bad.push(route.request().url());
      return route.abort();
    });
    // 预览读取随应用发布的公开条目，实际检索与权限由原生测试覆盖。
    const guideEntries = {};
    for (const [value, locale] of [
      ["zh", "zh-Hans"],
      ["en", "en"],
    ]) {
      const guide = JSON.parse(
        await readFile("../locales/" + locale + "/guide.json", "utf8"),
      );
      guideEntries[value] = Object.keys(guide)
        .filter((key) => key.endsWith(".title"))
        .map((key) => {
          const [, topic, id] = key.split(".");
          return {
            topic,
            id,
            title: guide[key],
            body: guide[key.slice(0, -5) + "body"],
          };
        });
    }
    const hostScript = [
      ({ palettes, icon, guideEntries }) => {
        // 让浏览器的快捷键提示与模拟宿主平台一致。
        const previewMac = location.search === "?mac-layout";
        Object.defineProperty(navigator, "platform", {
          value: previewMac ? "MacIntel" : "Win32",
        });
        Object.defineProperty(navigator, "clipboard", {
          value: {
            // 仅记录模拟邮件的复制结果，不读写系统剪贴板。
            writeText: async (text) => {
              window.copiedText = text;
            },
            readText: async () => {
              if (window.noPaste) throw new Error("not available");
              return window.pasteSample ?? " qa-test-code ";
            },
          },
        });
        const prefs = {
          models: [
            {
              id: "sample-key",
              name: "project",
              model: "deepseek-flash",
              provider: "DeepSeek",
            },
          ],
          activeModel: "sample-key",
          canAskGuide: true,
          palettes,
          name: "Owl",
          version: "2.0.0",
          platform: previewMac ? "macos · aarch64" : "windows · x86_64",
          lang: "zh",
          auto: true,
          providers: Object.entries({
            gmail: "Gmail",
            outlook: "Outlook.com",
            icloud: "iCloud 邮箱",
            qq: "QQ 邮箱",
            163: "网易 163",
            126: "网易 126",
            yeah: "网易 Yeah",
            yahoo: "Yahoo 邮箱",
            m365: "Microsoft 365",
            tencent: "腾讯企业邮",
            aliyun: "阿里企业邮",
            feishu: "飞书邮箱",
            custom: "手动配置",
          }).map(([id, name]) => ({
            id,
            name,
            domains: id === "outlook" ? ["msn.com"] : [],
            imap:
              id === "icloud" ? "imap.mail.me.com:993" : "imap.example.invalid",
            smtp:
              id === "icloud" ? "smtp.mail.me.com:587" : "smtp.example.invalid",
            help: id === "icloud",
            hint:
              id === "icloud"
                ? "请使用完整的 iCloud 邮箱地址和在 Apple 账户中生成的 App 专用密码。"
                : "",
            oauth: ["outlook", "m365"].includes(id)
              ? true
              : id === "gmail"
                ? false
                : null,
          })),
          accounts: [
            {
              index: 0,
              key: "qa",
              email: "work@example.com",
              provider: "m365",
              imap: "imap.example.invalid",
              smtp: "smtp.example.invalid",
              hasCredential: true,
              oauth: true,
              syncLevel: "syncing",
              linkError: "测试写回失败",
              link: {
                enabled: false,
                star: true,
                seen: false,
                archive: false,
                junk: false,
                trash: false,
                confirm: [false, false, false, false, false],
              },
              enabled: true,
              visible: true,
            },
          ],
          appearance: {
            skin: "night",
            density: "standard",
            hide_avatars: false,
          },
          layout: {},
          proxy: { selected: [], mode: "System", endpoint: "" },
          notifications: {
            mail: true,
            tasks: true,
            badge: true,
            close_to_tray: true,
          },
        };
        const sample = {
          id: "0",
          owner: "qa",
          sender: "Owl QA",
          title: "测试邮件 0",
          folder: "Inbox",
          time: 1760000000,
          quadrant: "Q2",
        };
        let task;
        window.operations = [];
        window.__TAURI_INTERNALS__ = {
          invoke: async (cmd, { op, input }) => {
            window.operations.push({ op, input });
            // 只模拟安装请求和版本检查，禁止下载或启动安装器。
            if (op === "upgrade") {
              if (input.install && window.syncAtInstall) {
                window.syncAtInstall = false;
                window.statusFixture.syncing = true;
                window.statusFixture.updateBlock = "error.updateSync";
                throw { code: "error.updateSync" };
              }
              if (input.install) throw { code: "action.cancelled" };
              return window.statusFixture?.update;
            }
            if (op === "attach") return [{ name: "表格.csv", len: 1536 }];
            if (op === "detach") return [];
            if (op === "syncAccount") {
              await new Promise(
                (resolve) => (window.finishSyncAccount = resolve),
              );
              window.statusFixture = {
                deliveries: {
                  qa: {
                    syncLevel: "ok",
                    folderStatus: {
                      junk: "checked",
                      downloaded: 0,
                      skipped: 0,
                      extraError: false,
                    },
                    skippedCount: 1,
                    skippedVersion: 1,
                    syncStatus:
                      "13:48 已同步 · 新增 0 封，跳过 1 封（单封超过 16 MiB）",
                  },
                },
              };
              return;
            }
            // 仅用会话引用模拟按封补同步，超限项不允许发起请求。
            if (op === "deliveryPreview" && input.recovered)
              return {
                reception: "live",
                lastSuccess: Date.now() / 1000,
                logs: [],
              };
            if (op === "deliveryPreview")
              return {
                reception: "fallback",
                liveState: "compatible",
                lastSuccess: new Date().setHours(14, 31, 0, 0) / 1000,
                nextCheck: new Date().setHours(14, 32, 0, 0) / 1000,
                nextLive: new Date().setHours(38, 31, 0, 0) / 1000,
                logs: [
                  {
                    id: 1,
                    at: new Date().setHours(14, 31, 0, 0) / 1000,
                    code: "SYNC-203",
                    title: "实时收信能力探测失败",
                    detail: "离线示例 · 已转为定时检查",
                  },
                ],
              };
            if (op === "recheckLive") return;
            if (op === "serverFolders" && window.folderLoadFailure) {
              window.folderLoadFailure = false;
              throw { code: "error.retry" };
            }
            if (op === "serverFolders")
              return {
                plan: window.folderPlan ?? {
                  archive: false,
                  trash: false,
                  custom: [],
                },
                names: window.folderNames ?? [
                  { id: "local-id", label: "项目 <img>" },
                ],
              };
            if (op === "settings" && input.action === "accountFolders") {
              window.folderPlan = input.value;
              return;
            }
            if (op === "syncLogs")
              return [
                {
                  id: 1,
                  at: new Date().setHours(14, 31, 0, 0) / 1000,
                  code: "SYNC-203",
                  title: "实时收信能力探测失败",
                  detail: "能力探测 · IMAP 响应格式异常 · 共 2 次",
                },
              ];
            if (op === "settings" && input.action === "accountDelivery") {
              window.demoMode = input.value;
              return;
            }
            if (op === "skippedMail")
              return [
                {
                  token: "demo-one",
                  folder: "Spam",
                  subject: "冬季刊 · 印刷校样",
                  address: "press@example.invalid",
                  sent: false,
                  time: 1798426800,
                  size: 21495808,
                  reason: "large",
                },
                ...(window.statusFixture.deliveries.qa.skippedCount > 1
                  ? [
                      {
                        token: "over-limit",
                        subject: "冬季刊 · 全部原图",
                        sent: true,
                        address: "editor@example.invalid",
                        size: 44040192,
                        time: null,
                        reason: "large",
                      },
                    ]
                  : []),
              ];
            if (op === "recoverMail") {
              if (window.rejectRecovery) throw { code: "error.stale" };
              const row = window.statusFixture.deliveries.qa;
              row.recovering = input.token;
              window.finishRecovery = () =>
                Object.assign(row, {
                  recovering: null,
                  skippedCount: 0,
                  skippedVersion: 3,
                  syncLevel: "ok",
                  syncStatus: "已补同步 1 封邮件",
                });
              return;
            }
            if (op === "authorize" && window.holdLogin) {
              await new Promise((done) => (window.finishLogin = done));
              window.finishLogin = undefined;
              throw { code: "login.cancelled" };
            }
            if (op === "cancelLogin" && window.holdLogin)
              return window.finishLogin?.();
            if (op === "reopenLogin" && window.holdLogin) return;
            if (op === "authorize" && window.cancelFixture)
              throw { code: "login.cancelled" };
            // 仅在模拟邮箱里回读已保存的联动选项，保留独立的同步状态。
            if (op === "account" && input.action === "link") {
              prefs.accounts[input.index].link = JSON.parse(
                JSON.stringify(input.value),
              );
              return;
            }
            if (op === "account" && input.action === "network") {
              const { mode, endpoint, selected } = input;
              prefs.proxy = { mode, endpoint, selected };
              return "";
            }
            if (op === "initial") {
              const result = JSON.parse(JSON.stringify(prefs));
              // 模拟切换前发出的偏好读取晚到。只回退快照中的语言字段。
              if (window.staleLanguage) {
                result.lang = "zh";
                result.languageRevision = 0;
                window.staleLanguage = false;
              }
              // 仅在收信策略用例中返回多邮箱，不增加范围和实际网络请求。
              if (window.deliveryDemo)
                result.accounts = ["work", "daily", "team", "backup"].map(
                  (name, index) => ({
                    ...result.accounts[0],
                    index,
                    key: name,
                    email: name + "@example.com",
                    provider: ["m365", "gmail", "custom", "icloud"][index],
                    linkError: null,
                    syncLevel: index === 3 ? "error" : "ok",
                    syncStatus: [
                      "14:32 已同步 · 新增 1 封",
                      "14:32 已同步 · 新增 0 封",
                      "14:31 已同步 · 新增 0 封",
                      "14:31 连接超时",
                    ][index],
                    reception: ["live", "live", "poll", "retry"][index],
                    simulated: index === 1,
                    liveState: index === 2 ? "unsupported" : null,
                    nextLive:
                      index === 2
                        ? new Date().setHours(38, 31, 0, 0) / 1000
                        : null,
                    deliveryMode: index === 2 ? window.demoMode : null,
                    folderStatus:
                      index === 2
                        ? {
                            junk: "checked",
                            downloaded: 2,
                            skipped: 1,
                            extraError: false,
                          }
                        : null,
                    nextCheck:
                      index > 1
                        ? new Date().setHours(14, 32, 0, 0) / 1000
                        : null,
                    lastSuccess: new Date().setHours(14, 31, 0, 0) / 1000,
                    retrySeconds: index === 3 ? 30 : null,
                  }),
                );
              return result;
            }
            if (op === "security") {
              if (input.action === "open") return sample;
              if (input.action === "list")
                return {
                  counts: [1, 1, 1, 0, 0, 1, 0, 0],
                  total: 1,
                  rows: [
                    {
                      ...sample,
                      from: sample.sender,
                      status: "review",
                      items: [
                        {
                          kind: "图片",
                          host: "images.example.org",
                          count: 1,
                          image: true,
                        },
                      ],
                    },
                  ],
                  history: [],
                  senders: {},
                };
            }
            if (op === "approve") {
              window.pendingReports = window.pendingReports.filter(
                (x) => !input.ids.includes(x.id),
              );
              return;
            }
            if (op === "report") {
              window.reports = [
                {
                  owner: "qa",
                  id: "qa-manual",
                  time: Date.now() / 1000,
                  sources: 2,
                  kind: "weekly",
                  model: "Offline",
                  title: "本周工作报告",
                  body: "## 工作进展\n\n本周任务已完成。",
                  preview: "工作进展",
                  originId: "manual_report",
                  origin: "手动报告",
                },
                {
                  owner: "qa",
                  id: "qa-archive",
                  time: Date.now() / 1000 - 86400 * 12,
                  sources: 0,
                  kind: "daily",
                  model: "Offline",
                  title: "昨日重要邮件汇总",
                  body: "留意交付时间",
                  preview: "留意交付时间",
                  originId: "scheduled",
                  origin: "定时报告",
                },
              ];
              if (window.partialReport) {
                // 同时到达的旧报告排在第一位，必须打开本批次已保存的版本。
                window.reports.reverse();
                window.pendingReports = [
                  {
                    id: "report-pending",
                    label: "周报审批",
                    target: "third@example.invalid",
                    requested: "仅本次",
                    group: "qa",
                    account: "third@example.invalid",
                    run: "qa1",
                    originId: "manual_report",
                    origin: "手动报告",
                  },
                  {
                    id: "similar",
                    label: "周报审批",
                    target: "第二周",
                    group: "qa",
                    account: "third@example.invalid",
                    run: "qa2",
                    originId: "manual_report",
                    origin: "手动报告",
                    requested: "仅本次",
                  },
                  {
                    id: "other",
                    label: "周报审批",
                    target: "其他邮箱",
                    group: "other",
                    account: "other@example.invalid",
                    run: "qa3",
                    originId: "manual_report",
                    origin: "手动报告",
                    requested: "仅本次",
                  },
                ];
                return { generated: ["qa-manual"], failed: 1, pending: 1 };
              }
              return { generated: ["qa-manual"], failed: 0, pending: 0 };
            }
            if (op === "config") {
              if (
                input.page === "mailTrace" &&
                input.owner === "qa" &&
                input.id === "0" &&
                input.run === "qa-flow-0002"
              )
                return [
                  [1759999998, "queued", "等待处理"],
                  [1760000000, "failed", "离线任务处理详情"],
                ];
              if (input.page === "ai" && window.simulateKeyFailure) {
                window.simulateKeyFailure = false;
                throw new Error("offline key metadata");
              }
              if (input.page === "chatSelection") {
                return input.keys
                  .filter(([, id]) => id !== window.unavailableId)
                  .map(([owner, id]) => ({
                    ...sample,
                    owner,
                    id,
                    title: "测试邮件 " + id,
                  }));
              }
              if (input.page === "chatPicker") {
                const rows = [
                  sample,
                  { ...sample, id: "1", title: "测试邮件 1" },
                ].filter((r) => r.title.includes(input.query));
                return { rows, total: rows.length, limit: 20 };
              }
              if (input.page === "reports") {
                if (window.failOnce) {
                  window.failOnce = false;
                  throw new Error("QA offline");
                }
                return (window.reports || []).map(({ body, ...header }) => ({
                  ...header,
                  bodyMatch:
                    !!input.query && body.toLowerCase().includes(input.query),
                }));
              }
              if (input.page === "ai")
                return {
                  keys: [
                    {
                      ...prefs.models[0],
                      provider: "DeepSeek",
                      endpoint: "https://example.invalid",
                    },
                    {
                      id: "qa-second",
                      name: "备用连接",
                      provider: "OpenAI",
                      model: "demo",
                      endpoint: "https://standby.invalid",
                    },
                  ],
                  active: prefs.activeModel,
                  presets: [
                    ["OpenAI", "https://example.invalid", "demo"],
                    [
                      "DeepSeek",
                      "https://deepseek.example.invalid",
                      "deepseek-flash",
                    ],
                    ["豆包", "https://doubao.example.invalid", "demo-2"],
                    ["通义千问", "https://qwen.example.invalid", "qwen"],
                    ["自定义", "", ""],
                  ],
                };
              if (input.page === "translation")
                return { style: "Auto", terms: "" };
              if (input.page === "control")
                return {
                  inherited: true,
                  models: [],
                  targets: [],
                  days: 30,
                  demand: false,
                  fields: [{ id: "subject", name: "主题" }],
                  sources: [{ id: "incoming", name: "收件规则" }],
                  presets: [{ name: "全部关闭", active: true }],
                  privacy: {
                    hidden: [],
                    targets: null,
                    mask_email: false,
                    mask_phone: false,
                    blocked: false,
                    local: false,
                  },
                  rows: [
                    ["mail_read", "读取邮件", "mail"],
                    ["tasks", "创建待办", "todo"],
                    ["read", "提供邮件内容", "model"],
                  ].map(([id, label, group]) => ({
                    id,
                    label,
                    group,
                    decision: "deny",
                    effective: "deny",
                    detail: "离线验证",
                    limit: null,
                    fixed: false,
                  })),
                  simulation: input.simulate
                    ? {
                        actions: ["测试操作"],
                        decision: "拒绝",
                        reasons: [],
                        model: false,
                      }
                    : null,
                };
              if (input.page === "usage")
                return {
                  budget: {
                    limits: input.key ? [120, 0, 0, 0] : [0, 0, 0, 0],
                    warning: input.key ? 75 : 80,
                    overflow: "Automation",
                  },
                  used: [0, 243, 0, 243098],
                  total: 243098,
                  keys: [
                    {
                      ...prefs.models[0],
                      provider: "DeepSeek",
                      active: true,
                      totals: {
                        calls: 245,
                        errors: 2,
                        missing: 2,
                        input: 172404,
                        output: 70694,
                      },
                    },
                  ],
                };
              if (input.page === "audit") return [];
              if (input.page === "approvals")
                return window.pendingReports || [];
              if (input.page === "reportDetail")
                return window.reports.find((r) => r.id === input.id).body;
              if (input.page === "reportSources")
                return input.id === "qa-manual" ? [sample, null] : [];
              if (input.page === "analysis")
                return {
                  versions: window.readerVersions ?? [],
                  suggested: "zh-Hans",
                  paused: [
                    {
                      id: "translation-1",
                      model: "QA",
                      target: "简体中文",
                      done: 2,
                      total: 8,
                    },
                  ],
                };
              if (input.page === "history" && window.historyGate)
                await window.historyGate;
              if (input.page === "history" && window.emptyHistory) return [];
              if (input.page === "history")
                return [
                  {
                    id: "prior",
                    pinned: false,
                    time: 1700000000000,
                    title: "本地归档",
                  },
                ];
              if (input.page === "turns" && input.before === 1)
                return {
                  start: 0,
                  turns: [{ ask: "上一页问题", answer: "上一页回答" }],
                };
              if (input.page === "turns")
                return {
                  start: 1,
                  originals: [{ owner: "qa", id: "0", title: "测试邮件 0" }],
                  mails: [["qa", "0"]],
                  turns: [{ ask: "归档问题", answer: "归档回答" }],
                };
              if (input.page === "vaultStatus")
                return { master: 1, legacy: 0, cleanup: 0 };
              if (input.page === "credentials")
                return window.credentialSamples
                  ? [
                      {
                        name: "work@example.com",
                        kind: "Password",
                        status: "Encrypted",
                        index: 0,
                      },
                      {
                        name: "归档连接",
                        kind: "ApiKey",
                        status: "Pending",
                        index: 1,
                      },
                      {
                        name: "待清理邮箱",
                        kind: "OAuth",
                        status: "Cleanup",
                        index: 2,
                      },
                    ]
                  : [];
              if (input.page === "reportPlan")
                return {
                  model: "Offline",
                  modelId: "sample",
                  accounts: [
                    { key: "qa", email: "work@example.com", reason: null },
                    ...(window.partialReport
                      ? ["second", "third"].map((key) => ({
                          key,
                          email: key + "@example.invalid",
                          reason: null,
                        }))
                      : []),
                    {
                      key: "blocked",
                      email: "blocked@example.com",
                      reason: "缺少权限",
                    },
                  ],
                };
              if (input.page === "activitySteps")
                return [[input.time, "done", "按需读取的任务步骤"]];
              if (input.page === "activityMatches")
                return input.query === "按需读取的任务步骤"
                  ? ["qa-flow-0002"]
                  : [];
              // 全部活动共用同一时钟，覆盖同秒排序、长文本换行和不同来源的分类色。
              if (
                input.page === "activity" &&
                ["all", "runs", "audit"].includes(input.group)
              ) {
                const time = Math.floor(Date.now() / 1000);
                const runs = ["waiting", "done", "failed"].map((state, i) => ({
                  run: "qa-flow-000" + i,
                  owner: "qa",
                  remote: false,
                  state,
                  title: "仅展开时显示的任务内容",
                  category: ["邮件四象限分类", "每日重要邮件汇总", "会议提醒"][
                    i
                  ],
                  time: time - i * 120,
                  detail: "离线任务处理详情",
                }));
                const audit = [
                  { time, action: "读取邮件正文", result: "本次允许" },
                ];
                if (input.group === "runs") return { runs };
                if (input.group === "audit") return { audit };
                return {
                  runs,
                  audit,
                  calls: [
                    {
                      time,
                      task: "总结邮件",
                      name: "project",
                      model: "deepseek-flash",
                      ms: 460,
                      input: 200,
                      output: 82,
                    },
                  ],
                  logs: [
                    {
                      id: 10,
                      time,
                      title: "收信失败",
                      category: "同步",
                      code: "SYNC-01",
                      severity: "error",
                      state: "错误",
                      detail:
                        "2026-12-01 11:20:00  错误  同步  SYNC-01  收信失败  邮箱 #2\nOwl 2.0.0 · macOS · #10\n请检查收信地址和网络代理。",
                    },
                    {
                      id: 11,
                      time: time - 30,
                      title: "登录已过期",
                      category: "凭据",
                      code: "AUTH-01",
                      severity: "warning",
                      state: "警告",
                      detail:
                        "2026-12-01 11:19:30  警告  凭据  AUTH-01  登录已过期  邮箱 #1\nOwl 2.0.0 · macOS · #11\n请在邮箱管理中重新授权。",
                    },
                    {
                      id: 12,
                      time: time - 180,
                      title: "启动完成",
                      category: "桌面",
                      severity: "info",
                      state: "信息",
                      detail: "已加载本机设置。",
                    },
                  ],
                };
              }
              if (input.page === "activity" && input.group === "execution")
                return {
                  runs: ["failed", "uncertain", "waiting"].map((state, i) => ({
                    run: "qa-operation-" + i,
                    owner: "qa",
                    remote: true,
                    state,
                    title: ["写回失败", "提交结果待核对", "排队中"][i],
                    category: "服务商联动",
                    time: 1760000000 - i,
                    events:
                      i === 1
                        ? [
                            [
                              1760000000 - 4,
                              "queued",
                              "本机已完成，等待服务商写回",
                            ],
                            [
                              1760000000 - 2,
                              "submitting",
                              "已核验授权，正在提交服务商",
                            ],
                            [
                              1760000000 - 1,
                              "uncertain",
                              "服务商未确认，请先核对远端结果",
                            ],
                          ]
                        : [],
                    detail: "验证专用操作",
                  })),
                };
              if (input.page === "activity" && input.group === "calls")
                return {
                  calls: [
                    {
                      time: Math.floor(Date.now() / 1000),
                      task: "翻译正文",
                      name: "project",
                      provider: "DeepSeek",
                      model: "deepseek-flash",
                      ms: 1432,
                      input: 123,
                      output: 86,
                      preparation: 513,
                      reuse: 2,
                      sync: true,
                      timing: {
                        queue_ms: 12,
                        credential_ms: 500,
                        client_ms: 1,
                        vault_db_ms: 2,
                        vault_unlock_ms: 496,
                        record_us: 125,
                      },
                      run: "qa-run-1",
                      attempt: 1,
                      source: "邮件翻译",
                    },
                    {
                      time: Math.floor(Date.now() / 1000) - 60,
                      task: "测试连接",
                      name: "备用连接",
                      provider: "OpenAI",
                      model: "demo",
                      ms: 233,
                      timing: {
                        waiting: "Client",
                        queue_ms: 0,
                        credential_ms: 0,
                        client_ms: 0,
                      },
                      failed: true,
                      error: "连接超时",
                    },
                  ],
                };
              if (input.page === "activity")
                return {
                  logs: [
                    {
                      id: 1,
                      time: Math.floor(Date.now() / 1000),
                      title: "启动完成",
                      category: "桌面",
                      severity: "info",
                      state: "信息",
                      detail: "Owl QA",
                    },
                    {
                      id: 2,
                      time: Math.floor(Date.now() / 1000) - 8 * 86400,
                      code: "RUNTIME-02",
                      help: "请检查邮箱和网络。",
                      context: "邮箱 #2",
                      version: "2.0.0",
                      system: "macOS",
                      title: "历史日志",
                      category: "同步",
                      severity: "warning",
                      state: "警告",
                      detail: "测试",
                    },
                  ],
                };
              if (input.page === "safety")
                return {
                  events: [
                    {
                      owner: "qa",
                      kind: "远程图片",
                      action: "仅本次加载",
                      time: 1760000000,
                    },
                  ],
                  rules: ["studio.invalid", "gallery.invalid"].map(
                    (host, i) => ({
                      host,
                      kind: "远程图片",
                      block: !!i,
                      paused: !!i,
                      rule: {
                        host,
                        owner: i ? null : "qa",
                        scope: i ? "domain" : { sender: "qa@example.invalid" },
                      },
                    }),
                  ),
                };
              const feedback = {
                spam: {
                  caps: [
                    ["mail_read", "读取邮件"],
                    ["analyze", "自动化与报告数据"],
                  ],
                  missing: ["读取邮件"],
                  ask: 0,
                  denied: 0,
                  model: false,
                  meeting: "",
                  confirm: false,
                },
              };
              if (input.page === "rulePreview") return feedback;
              const schedule = { days: Array(7).fill(true), minutes: 540 };
              if (input.page === "rules")
                return structuredClone(
                  window.ruleSnapshot || {
                    enabled: ["security", "spam"],
                    vision: false,
                    feedback,
                    levels: { mail_read: "deny", analyze: "ask" },
                    scopes: {},
                    daily: schedule,
                    weekly: {
                      days: [false, false, false, false, true, false, false],
                      minutes: 1020,
                    },
                  },
                );
              if (input.page === "storage")
                return {
                  policy: {
                    enabled: false,
                    image_mib: 256,
                    image_days: 30,
                    log_days: 30,
                    log_kib: 0,
                    analysis_days: 0,
                    task_days: 0,
                    report_days: 0,
                    content_days: 0,
                    orphans: false,
                  },
                  mailboxes: [
                    {
                      key: "qa",
                      bytes: 1000,
                      cached: 2,
                      messages: 3,
                      files: 0,
                      images: 512,
                      results: 0,
                      pictureCount: 1,
                    },
                  ],
                  messages: 3,
                  images: 82200,
                  cached: 2,
                  unused: 106496,
                  chats: 0,
                  disk: 10700000,
                  mailSize: 4800000,
                  attachments: 2,
                  files: 501870,
                  systemSize: 4800000,
                  workSize: 8294,
                  freePages: 106496,
                  categories: [
                    ["orphans", 0, 0],
                    ["pictures", 11, 82200],
                    ["updates", 0, 0],
                    ["analyses", 88, 224768],
                    ["reports", 0, 0],
                    ["chats", 0, 0],
                    ["calls", 100, 38912],
                    ["tasks", 103, 130560],
                    ["content", 137, 10650],
                    ["runtime", 134, 20480],
                  ],
                  custom: true,
                  home: "/Users/example/owl-data",
                  logHome: "/Users/example/owl-data",
                  updateSize: 0,
                  packages: 0,
                  partial: 0,
                };
              if (input.page === "accounts")
                return {
                  templates: [
                    {
                      id: "11111111-2222-4333-8444-555555555555",
                      tenant: "Personal",
                    },
                    {
                      id: "99999999-8888-4777-8666-555555555555",
                      tenant: {
                        Directory: "aabbccdd-eeee-4777-8555-aaaabbbbcccc",
                      },
                    },
                  ],
                  managed: null,
                  blockDevice: false,
                };
            }
            if (op === "state" && window.languageFailure) {
              const code = window.languageFailure;
              delete window.languageFailure;
              throw { code, message: "未审核说明 /private/test" };
            }
            if (op === "state" && window.statusFailure) {
              window.statusFailure = false;
              throw "未登记的底层错误 /private/secret";
            }
            if (op === "state")
              return {
                ...window.statusFixture,
                revision: window.revision ?? 1,
                dueBatch: window.dueBatch,
              };
            if (op === "list" && input.matrix)
              return {
                Q2: { total: 1, offset: 0, rows: [sample] },
                none: { total: 0, offset: 0, rows: [] },
              };
            if (op === "tasks") {
              if (input.action === "alerts")
                return [
                  {
                    id: "demo",
                    title: "确认下周设计评审时间",
                    due: 1760000000,
                  },
                  { id: "other", title: "更新项目周报", due: 1759900000 },
                ];
              if (input.action === "dismissAlerts") {
                if (window.dueBatch !== input.batch) return false;
                window.dueBatch = 0;
                return true;
              }
              if (input.action === "linked")
                return [{ title: "查看样本", id: "sample-task", done: false }];
              if (input.action === "board")
                return {
                  counts: { Open: task ? 1 : 0 },
                  rows: task ? [{ item: task, filters: ["Open"] }] : [],
                };
              if (input.action === "new") {
                task = {
                  ...input,
                  id: "task",
                  source: { ...input.mail, subject: sample.title },
                };
                return [];
              }
              if (input.action === "source") return sample;
            }
            if (op === "list" && input.query === "QA-empty")
              return { rows: [], total: 0, counts: { Inbox: 10000 } };
            if (
              op === "list" &&
              input.query === "QA-retry" &&
              !window.triedList
            ) {
              window.triedList = true;
              await new Promise((resolve) => (window.releaseList = resolve));
              throw new Error("offline list");
            }
            if (op === "list" && window.newMail && input.anchor) {
              const position = Number(input.anchor.id) + 1;
              const offset = position - 20;
              return {
                anchor: position,
                offset,
                total: 10001,
                counts: { Inbox: 10001 },
                rows: Array.from({ length: 100 }, (_, i) => ({
                  ...sample,
                  owner: "qa",
                  id: String(offset + i - 1),
                  title: "测试邮件 " + (offset + i - 1),
                })),
              };
            }
            if (op === "list")
              return {
                rows: Array.from(
                  { length: Math.min(100, 10000 - input.offset) },
                  (_, i) => ({
                    id: String(i + input.offset),
                    owner: "qa",
                    sender: "Owl QA",
                    quadrant: ["Q1", "Q2", "Q3", "Q4"][i % 4],
                    title: "测试邮件 " + (i + input.offset),
                    time: 1760000000,
                    folder: "Inbox",
                    snippet: "本地样本 · 仅用于回归验证",
                    ...window.fixtureLabels?.[i + input.offset],
                  }),
                ),
                total: 10000,
                counts: { Inbox: 10000 },
              };
            if (op === "images") return { 0: icon };
            if (op === "read")
              return {
                trace:
                  input.id === "0"
                    ? {
                        run: "qa-flow-0002",
                        label: "会议提醒",
                        state: "failed",
                        updated: 1760000000,
                      }
                    : null,
                title: "示例通知",
                from: "test@example.invalid",
                files: [],
                links: [],
                domains: [
                  "example.invalid",
                  "studio.invalid",
                  "blocked.invalid",
                ],
                sources: [
                  "example.invalid",
                  "studio.invalid",
                  "blocked.invalid",
                ].map((host, i) => ({
                  host,
                  count: 1,
                  sender: "example@example.invalid",
                  approved: i === 0,
                  blocked: i === 2,
                  locked: false,
                  rules:
                    i === 0
                      ? [{ owner: "qa", scope: "domain", block: false, host }]
                      : [],
                })),
                approved: ["example.invalid"],
                body: "纯文本",
                html: '<style>.cta{display:inline-block;padding:12px 24px;background:green;color:white}body{background-image:url(https://example.invalid/pixel)}</style><center><a class="cta" href="https://example.invalid" onclick="alert(1)">View workflow</a></center><table width="304"><thead><tr><th width="18">Status</th><th width="100%">Job</th><th>Annotations</th></tr></thead></table><img src="https://example.invalid/a" onerror="alert(2)"><script>parent.bad=1</script><form><input></form>',
              };
            if (op === "stationery")
              return input.action === "load"
                ? { subject: "模拟模板", body: "纯文本模板", blocks: null }
                : [{ name: "回信示例", id: 1 }];
            if (op === "picture")
              return { index: 0, picture: { name: "local.png", data: icon } };
            if (op === "compose")
              return {
                id: "draft",
                meta: null,
                blocks: null,
                pictures: [],
                from: "work@example.com",
                subject: "",
                to: "",
                cc: "",
                body: "",
                files: [],
              };
            if (
              op === "settings" &&
              input.action === "modelTest" &&
              window.pendingTest
            ) {
              return new Promise(
                (_, reject) =>
                  (window.abortCheck = () => {
                    window.pendingTest = false;
                    reject({ code: "action.cancelled" });
                  }),
              );
            }
            if (op === "stopModel") {
              window.abortCheck();
              return;
            }
            if (op === "settings" && input.action === "modelCatalog")
              return Array.from({ length: 11 }, (_, i) => "qa-model-" + i);
            if (op === "settings" && input.action === "saveRules") {
              if (window.cancelRuleSave) throw { code: "action.cancelled" };
              window.ruleSnapshot = JSON.parse(
                JSON.stringify({ ...input.value, vision: false }),
              );
            }
            if (op === "settings" && input.action === "lang") {
              if (window.rejectLanguage) {
                window.rejectLanguage = false;
                throw "模拟写入失败";
              }
              prefs.lang = input.value;
              window.languageRevision = prefs.languageRevision =
                (prefs.languageRevision ?? 0) + 1;
              return {
                lang: prefs.lang,
                languageRevision: prefs.languageRevision,
                menuUpdated: true,
              };
            }
            if (op === "settings") prefs[input.action] = input.value;
            if (op === "guide") {
              const entries = guideEntries[prefs.lang];
              if (
                input.topic === "add" &&
                input.provider === "icloud" &&
                !input.query
              ) {
                return ["icloud", "protocols", "business"].map((key) =>
                  entries.find((a) => a.topic === input.topic && a.id === key),
                );
              }
              return entries
                .filter((a) =>
                  input.query
                    ? a.title.includes(input.query)
                    : a.topic === input.topic,
                )
                .slice(0, 3);
            }
            if (op === "ask" && input.reader && !input.resume) {
              const summary = input.kind === "summary";
              const item = {
                id: "result-" + window.operations.length,
                time: 1710000000,
                model: "QA",
                kind: summary ? "summary" : "translation",
                summaryLanguage: summary ? prefs.lang : null,
                title: summary ? "AI 摘要" : "译文与摘要",
                target: input.target,
                body: summary ? "本机摘要" : "本机译文",
                pairs: summary ? undefined : [["Original", "对照段落"]],
              };
              if (input.target === "de")
                return { temporary: { ...item, temporary: true } };
              window.readerVersions = [item, ...(window.readerVersions ?? [])];
              return { version: item.id };
            }
            if (op === "ask" && input.guideTicket && window.deferGuide) {
              return new Promise((resolve) => {
                window.endGuide = resolve;
              });
            }
            if (op === "stopGuide") {
              window.endGuide?.({ answer: "已取消的过期回答" });
              return;
            }
            if (op === "ask")
              return {
                session: "test",
                permit:
                  input.kind === "summary"
                    ? { kind: "邮件总结", token: "fixture", seconds: 850 }
                    : null,
                answer:
                  '**已总结** <img src="https://example.invalid"><a href="javascript:alert(1)">click</a>',
              };
          },
        };
      },
      {
        palettes,
        guideEntries,
        icon: await readFile("../assets/owl.png", "base64"),
      },
    ];
    await page.addInitScript(...hostScript);
    await checkJunk(browser, server.resolvedUrls.local[0], hostScript);
    await checkUpdate(browser, server.resolvedUrls.local[0], hostScript);
    await checkLanguage(browser, server.resolvedUrls.local[0], hostScript);
    await checkGuideLanguage(browser, server.resolvedUrls.local[0], hostScript);
    await checkDisplayScales(
      browser,
      engine.name(),
      server.resolvedUrls.local[0],
      hostScript,
    );
    await page.goto(server.resolvedUrls.local[0]);
    await page.locator(".list .row").first().waitFor();
    console.log(
      engine.name(),
      "模拟宿主导航至可见邮件（毫秒）",
      await page.evaluate(() => Math.round(performance.now())),
    );
    // 验证窄窗口中输入框、工具和窗口按钮不相交，拖动仅在空白区生效。
    // setViewportSize 可能早于 resize 事件返回。菜单会在窗口变化时关闭，
    // 等到布局和 ResizeObserver 更新完成再用键盘打开，避免误测为零个选项。
    const resizeWindow = async (size) => {
      await page.setViewportSize(size);
      await page.evaluate(
        () =>
          new Promise((done) =>
            requestAnimationFrame(() => requestAnimationFrame(() => done())),
          ),
      );
    };
    const before = page.viewportSize();
    await resizeWindow({ width: 800, height: 650 });
    await checkMailSort(page, engine.name());
    // 列表滚到边缘后继续滚轮，或程序请求滚到文档末尾，外壳都不能露白。
    const assertShell = async () => {
      const bounds = await page.evaluate(() => {
        window.scrollTo(0, 9999);
        return [
          scrollY,
          document.querySelector(".top").getBoundingClientRect().top,
          innerHeight -
            document.querySelector("footer.bar").getBoundingClientRect().bottom,
          getComputedStyle(document.documentElement).overscrollBehaviorY,
        ];
      });
      assert.deepEqual(bounds, [0, 0, 0, "none"]);
    };
    const footer = page.locator("footer.bar");
    const base = await footer.boundingBox();
    await page.evaluate(() => {
      window.statusFixture = {
        syncing: true,
        update: "v2.0.1",
        status: "正在同步邮件",
      };
    });
    await footer.locator(".spin").waitFor();
    assert.deepEqual(await footer.boundingBox(), base);
    await page.evaluate(() => {
      window.statusFailure = true;
    });
    const failure = footer.locator(".status-error span");
    await failure.waitFor();
    assert.deepEqual(await footer.boundingBox(), base);
    assert.equal(await failure.innerText(), "操作未完成，请重试");
    // 长文本布局使用本地合成文案，不依赖宿主透传任意异常。
    await failure.evaluate((el) => {
      el.textContent = "原信已变化\n" + "可复制的详细错误说明".repeat(60);
    });
    await failure.focus();
    assert.ok(
      await failure.evaluate((el) => el.scrollHeight > el.clientHeight),
    );
    assert.deepEqual(await footer.boundingBox(), base);
    await failure.press("Escape");
    await footer.locator(".status-error button").click();
    await page.evaluate(() => {
      window.statusFixture = undefined;
    });
    await footer.locator(".spin").waitFor({ state: "detached" });
    assert.deepEqual(await footer.boundingBox(), base);
    await page.locator(".list .row").first().hover();
    await page.mouse.wheel(0, -640);
    await assertShell();
    await page.locator(".top .search").hover();
    await page.mouse.wheel(0, 640);
    await assertShell();
    assert.equal(await page.locator(".top .search kbd").innerText(), "Ctrl K");
    await page.locator(".top .search input").click();
    for (const selector of [
      ".top .search",
      ".top > button",
      ".skin-menu summary",
      ".caption button",
    ]) {
      assert.ok(
        await page.locator(selector).evaluateAll(
          (list) =>
            list.length > 0 &&
            list.every((el) => {
              const b = el.getBoundingClientRect();
              return (
                b.left >= 0 &&
                b.right <= innerWidth &&
                el.contains(
                  document.elementFromPoint(
                    b.left + b.width / 2,
                    b.top + b.height / 2,
                  ),
                )
              );
            }),
        ),
      );
    }
    await page.locator(".caption [data-caption=toggle]").click();
    await page.locator(".top > .grow").dblclick({ position: { x: 5, y: 8 } });
    const pt = await page.locator(".top > .grow").boundingBox();
    // WebView2 中断鼠标手势后，即使又收到带主键的合并移动，也不得拖走窗口。
    await page.mouse.move(pt.x + 5, pt.y + 8);
    await page.mouse.down();
    await page.locator(".top").dispatchEvent("pointercancel");
    await page.mouse.move(pt.x + 12, pt.y + 13);
    await page.mouse.up();
    await page.mouse.move(pt.x + 5, pt.y + 8);
    await page.mouse.down();
    await page.mouse.move(pt.x + 10, pt.y + 14);
    await page.mouse.up();
    assert.deepEqual(
      await page.evaluate(() =>
        window.operations
          .filter((v) => v.op === "windowAction" && v.input.action !== "state")
          .map((v) => v.input.action),
      ),
      ["toggle", "toggle", "drag"],
    );
    await resizeWindow(before);
    // 键盘移动不触发读信或远程加载。
    const rows = page.locator(".list .row");
    await rows.first().focus();
    await page.keyboard.press("ArrowDown");
    assert.ok(await rows.nth(1).evaluate((e) => document.activeElement === e));
    assert.equal(await page.locator(".reader iframe").count(), 0);
    await page.keyboard.press("ArrowUp");
    assert.ok(await rows.first().evaluate((e) => document.activeElement === e));
    await checkMailNavigation(page);
    await checkViewportShell(page);
    assert.ok(
      await page.locator(".top .brand").evaluate((el) => el.naturalWidth > 0),
    );
    await checkDesktopInput(page);
    await page.locator(".row").first().click();
    assert.ok((await page.locator(".row").count()) < 32);
    const frame = page.frameLocator("iframe");
    await frame.getByText("View workflow").waitFor();
    assert.equal(
      await frame.getByText("Status", { exact: true }).evaluate((cell) => {
        const words = document.createRange();
        words.selectNodeContents(cell);
        return words.getClientRects().length;
      }),
      1,
      "窄邮件中的短表头应保持单行",
    );
    assert.equal(
      await frame.locator("a").evaluate((e) => getComputedStyle(e).paddingLeft),
      "24px",
    );
    assert.equal(
      await frame
        .locator("script,form,input,[href],[onerror],[onclick],img[src]")
        .count(),
      0,
    );
    await checkMailFrame(page.locator("iframe"));
    await page.locator("[data-sources]").click();
    const approved = page.locator('[data-source="example.invalid"]');
    await approved.getByText("隐藏图片").click();
    await approved.getByText("加载图片").waitFor();
    assert.ok(
      await page
        .locator('[data-source="blocked.invalid"] .primary')
        .isDisabled(),
    );
    assert.deepEqual(
      await page.evaluate(() =>
        window.operations
          .filter((v) => v.op === "images")
          .map((v) => [v.input.domain, v.input.automatic]),
      ),
      [["example.invalid", true]],
    );
    const capture = async (name) => {
      if (process.env.OWL_PREVIEW && engine.name() === "chromium")
        await page.screenshot({ path: "../target/parity-" + name + ".png" });
    };
    await capture("home");
    await page.locator(".sender-details summary").click();
    await page.locator(".sender-details[open] .popover").waitFor();
    await capture("sender-details");
    await page.keyboard.press("Escape");
    assert.equal(await page.locator(".sender-details[open]").count(), 0);
    const src = page.locator('[data-source="studio.invalid"]');
    await src.locator("[data-permission]").click();
    await page.getByRole("menuitem", { name: "信任此域名" }).waitFor();
    await capture("image-menu");
    await page.getByRole("menuitem", { name: "信任此域名" }).click();
    await src.getByText("全部邮箱").click();
    await capture("image-confirm");
    await src.getByText("取消").click();
    assert.equal(
      await page.evaluate(
        () =>
          window.operations.filter((v) => v.input?.action === "rule").length,
      ),
      0,
    );
    await checkReaderData(page, capture);
    await page.locator("[data-sources]").click();
    await page.locator(".quick").getByText("待办", { exact: true }).click();
    await page.getByRole("menuitem", { name: "查看样本" }).waitFor();
    await capture("linked-tasks");
    await page.keyboard.press("Escape");
    await page.getByText("阅读选项", { exact: true }).click();
    await capture("read-options");
    await page.getByRole("menuitem", { name: "放大正文" }).click();
    await page.waitForFunction(() =>
      document.querySelector("iframe")?.srcdoc.includes("zoom:110%"),
    );
    await page.getByText("阅读选项", { exact: true }).click();
    await page.getByRole("menuitem", { name: /恢复默认字号/ }).click();
    const quadrant = page.locator(".priority-select select");
    await quadrant.click();
    assert.equal(await page.locator("#owl-choices .priority").count(), 4);
    await capture("quadrant-options");
    await page.keyboard.press("Escape");
    // 会话临时授权只在用户从助手主动操作时建立。
    await page.locator(".top > button .lucide-sparkles").click();
    await page
      .locator(".assistant")
      .getByRole("button", { name: "总结", exact: true })
      .click();
    await page.locator(".assistant article strong").waitFor();
    await page.locator(".assistant").getByText("撤销授权").click();
    await page.waitForFunction(() =>
      window.operations.some((v) => v.op === "revokeGrant"),
    );
    assert.equal(
      await page.locator(".assistant").getByText("撤销授权").count(),
      0,
    );
    assert.equal(
      await page.locator(".assistant article img,.assistant article a").count(),
      0,
    );
    await page.locator(".assistant .tools button").last().click();
    await page.locator(".top > button .lucide-sparkles").click();
    await page.locator(".assistant").waitFor();
    assert.equal(
      await page.evaluate(
        () => window.operations.filter((v) => v.op === "ask").length,
      ),
      1,
    );
    await page.locator(".assistant .tools button").last().click();
    // 切换邮件不能混入其它原信的未发送输入。
    await page.locator(".top > button .lucide-sparkles").click();
    const question = page.locator(".assistant form input");
    await question.fill("尚未发送的本地问题");
    await page.locator(".row").nth(1).click();
    assert.equal(await question.inputValue(), "");
    await page.locator(".row").nth(0).click();
    assert.equal(await question.inputValue(), "尚未发送的本地问题");
    await page.getByTitle("收起助手", { exact: true }).click();
    await page.getByTitle("展开助手", { exact: true }).click();
    const attached = page.locator(".attached-mail");
    assert.match(
      await attached.locator("button").getAttribute("aria-label"),
      /^解除邮件关联/,
    );
    await attached.locator("button").click();
    await page.getByTitle("附带当前邮件").click();
    assert.equal(await attached.count(), 1);
    await page.getByText("添加邮件", { exact: true }).click();
    await page.locator(".pick-mail").nth(1).waitFor();
    await page.locator(".chat-picker input[role=switch]").waitFor();
    await checkSwitchGeometry(page, ".chat-picker");
    await capture("chat-picker");
    await page.locator(".chat-picker input[type=search]").fill("测试邮件 1");
    await page.locator(".pick-mail").click();
    await page.locator(".pick-mail[aria-pressed=true]").waitFor();
    await page.locator(".chat-picker .primary").click();
    assert.equal(await attached.count(), 2);
    await capture("chat-bound");
    await page.evaluate(() => {
      window.dueBatch = 1;
    });
    await page
      .locator(".due-banner")
      .getByRole("button", { name: "查看提醒", exact: true })
      .click();
    assert.equal(
      await page.locator(".due-banner dialog[open] .due-item").count(),
      2,
    );
    await capture("task-alerts");
    await page.keyboard.press("Escape");
    await page.locator(".due-banner").waitFor({ state: "detached" });
    await page.locator(".assistant:visible").waitFor();
    await page.evaluate(() => {
      window.revision = 2;
    });
    await page.waitForFunction(() =>
      window.operations.some((v) => v.input?.page === "chatSelection"),
    );
    assert.equal(await question.inputValue(), "尚未发送的本地问题");
    assert.equal(await attached.count(), 2);
    assert.ok(
      await page
        .locator(".assistant .tools")
        .evaluate((e) => e.clientHeight < 50 && e.scrollWidth <= e.clientWidth),
    );
    await attached.last().locator("button").click();
    await attached.first().locator("button").click();
    await page.getByText("未附带邮件").waitFor();
    await page.locator(".row").nth(1).click();
    await page.getByText("未附带邮件").waitFor();
    await page.getByTitle("多选邮件").click();
    await page.locator(".row").nth(0).click();
    await page.locator(".row").nth(1).click();
    await page.getByText("添加到助手").click();
    await attached.nth(1).waitFor();
    assert.equal(await attached.count(), 2);
    await page.locator(".row").nth(0).click();
    assert.equal(await question.inputValue(), "尚未发送的本地问题");
    await page.evaluate(() => {
      window.unavailableId = "1";
      window.revision = 3;
    });
    await attached.nth(1).waitFor({ state: "detached" });
    assert.equal(await attached.count(), 1);
    assert.match(await attached.innerText(), /测试邮件 0/);
    await page.evaluate(() => {
      window.unavailableId = undefined;
    });
    await page.locator(".assistant .tools button").last().click();
    // 两封邮件由用户选择后加入上下文，此时不应发起模型请求。
    await page.getByTitle("多选邮件").click();
    await page.locator(".row").nth(0).click();
    await page.locator(".row").nth(1).click();
    await page.getByText("添加到助手").click();
    assert.equal(await page.locator(".bindings .bar+.bar").count(), 2);
    assert.equal(
      await page.evaluate(
        () => window.operations.filter((v) => v.op === "ask").length,
      ),
      1,
    );
    await checkAssistantSwitch(page);
    await page.locator(".assistant .ai-tabs button").nth(1).click();
    await page.getByPlaceholder("搜索会话标题").fill("归档");
    // 编辑会话标题时，输入法的确认和候选词取消不能向宿主提交。
    const rename = page
      .locator(".assistant .history-item [title=重命名]")
      .first();
    await rename.click();
    const titleEdit = page.getByRole("textbox", {
      name: "会话标题",
      exact: true,
    });
    await titleEdit.fill("组合输入");
    for (const key of ["Enter", "Escape"]) {
      assert.equal(
        await titleEdit.evaluate((input, key) => {
          const ev = new KeyboardEvent("keydown", {
            key,
            bubbles: true,
            cancelable: true,
            isComposing: true,
          });
          return input.dispatchEvent(ev);
        }, key),
        true,
      );
      assert.equal(await titleEdit.inputValue(), "组合输入");
    }
    await titleEdit.press("Escape");
    await titleEdit.waitFor({ state: "hidden" });
    assert.equal(
      await page.evaluate(() =>
        window.operations.some((v) => v.input?.action === "renameSession"),
      ),
      false,
    );
    await page.getByTitle("本地归档").click();
    await page.getByText("归档回答", { exact: true }).waitFor();
    assert.equal(
      await page.getByText("上一页回答", { exact: true }).count(),
      0,
    );
    await page.getByText("查看更早的对话", { exact: true }).click();
    await page.getByText("上一页回答", { exact: true }).waitFor();
    assert.equal(await page.getByText("归档回答", { exact: true }).count(), 1);
    assert.equal(await page.locator(".assistant form").count(), 0);
    await page.getByText("沿用原邮件继续对话").click();
    assert.equal(await page.locator(".bindings .bar+.bar").count(), 1);
    await page.locator(".assistant form input").fill("继续归档会话");
    await page.locator(".assistant form button").click();
    await page.locator(".assistant article strong").waitFor();
    assert.equal(
      await page.locator(".assistant").getByText("撤销授权").count(),
      0,
    );
    const request = await page.evaluate(
      () => window.operations.filter((v) => v.op === "ask").at(-1).input,
    );
    assert.deepEqual(request.mails, [{ owner: "qa", id: "0" }]);
    assert.equal(request.mail, null);
    assert.equal(request.permit, undefined);
    assert.equal(request.session, "prior");
    await page.getByTitle("新会话").click();
    await resizeWindow({ width: 1550, height: 845 });
    await capture("mail");
    await page.locator(".assistant .tools button").last().click();
    await resizeWindow({ width: 1320, height: 820 });
    await checkReaderTranslations(page, capture);
    await page.getByText("继续翻译", { exact: true }).click();
    const resume = await page.evaluate(
      () => window.operations.filter((v) => v.op === "ask").at(-1).input,
    );
    assert.equal(resume.resume, "translation-1");
    assert.deepEqual(resume.mail, { owner: "qa", id: "0" });
    assert.equal(resume.session, undefined);
    // 从当前邮件定位单条运行。只展示历史，不触发重试。
    const trace = page.locator(".mail-trace");
    assert.equal(
      await page.evaluate(() =>
        window.operations.some((x) => x.input?.page === "mailTrace"),
      ),
      false,
    );
    await trace.locator("summary").click();
    await trace.locator(".run-step").nth(1).waitFor();
    assert.equal(await trace.locator(".run-step").count(), 2);
    assert.equal(
      await trace.locator(".run-state").last().getAttribute("data-tone"),
      "error",
    );
    await capture("mail-trace");
    await trace.locator("button").click();
    await page
      .locator('.activity details[open][data-run-id="qa-flow-0002"]')
      .waitFor();
    assert.equal(await page.locator(".activity details").count(), 1);
    await page
      .locator(".activity details[open]")
      .getByText("按需读取的任务步骤", { exact: true })
      .waitFor();
    assert.deepEqual(
      await page.evaluate(() =>
        window.operations
          .filter((v) => v.input?.page === "activitySteps")
          .map((v) => v.input.run),
      ),
      ["qa-flow-0002"],
    );
    await capture("mail-trace-linked");
    await page.locator(".settings-frame > .tools button").click();
    await page.locator(".row").nth(1).click();
    await page.locator(".message .sender-details").waitFor();
    assert.equal(await page.locator(".mail-trace").count(), 0);
    await page.locator(".row").first().click();
    await page.locator(".show-matrix").click();
    await page.locator(".bucket[data-q=Q2] .entry").waitFor();
    await checkMatrixNavigation(page);
    assert.equal(await page.locator(".bucket").count(), 4);
    await page.locator(".entry-main").click({ button: "right" });
    await capture("context-menu");
    await page.locator(".context").getByText("转为待办").click();
    await page.locator(".task-dialog [data-q=Q3]").click();
    await page.locator(".task-dialog .primary").click();
    await page.locator(".task-dialog").waitFor({ state: "detached" });
    await page.locator("[data-folder=Tasks]").click();
    await page.locator(".matrix.single .entry .task-tag").waitFor();
    await page.locator("[data-filter=Review]").click();
    await page.locator(".task-empty").getByText("暂无待确认事项").waitFor();
    await page.locator("[data-filter=Open]").click();
    await page.locator(".seg button").last().click();
    await page.locator(".bucket[data-q=Q3] .entry").waitFor();
    await capture("tasks");
    await page.locator(".seg button").first().click();
    await page.locator(".matrix.single .entry .lucide-mail").click();
    await page.locator(".reader iframe").waitFor();
    await page.getByTitle("返回待办事项").click();
    await page.locator(".matrix.single .entry").waitFor();
    await page.locator("[data-folder=Inbox]").click();
    const scrollStart = await page.evaluate(() => performance.now());
    await page
      .locator(".list .scroll")
      .evaluate(
        (e) => (e.scrollTop = 6850 * e.querySelector(".row").offsetHeight),
      );
    await page.getByText("测试邮件 6850", { exact: true }).waitFor();
    console.log(
      engine.name(),
      "万封邮件定位到第 6851 封（毫秒，含测试驱动等待）",
      await page.evaluate(
        (start) => Math.round(performance.now() - start),
        scrollStart,
      ),
    );
    assert.ok((await page.locator(".list .row").count()) < 32);
    // 重新挂载列表时只有虚拟行进入实际可视区才算恢复。覆盖首批和远端窗口。
    for (const i of [6850, 52]) {
      const list = page.locator(".list .scroll");
      await list.evaluate((e, n) => {
        e.scrollTop = n * e.querySelector(".row").offsetHeight + 7;
      }, i);
      const row = page.locator('[data-mail-index="' + i + '"]');
      await row.waitFor();
      const before = await list.evaluate((e) => e.scrollTop);
      await page.locator("[data-settings-button]").click();
      await page.locator(".settingsNav").waitFor();
      await page.getByRole("button", { name: "关闭设置", exact: true }).click();
      await row.waitFor();
      assert.equal(await list.evaluate((e) => e.scrollTop), before);
      assert.ok(
        await row.evaluate((e) => {
          const area = e.closest(".scroll").getBoundingClientRect();
          const rect = e.getBoundingClientRect();
          return rect.bottom > area.top && rect.top < area.bottom;
        }),
      );
    }
    // 通过真实滚动触发相邻页预读，跨界后直接复用，再模拟新信从顶部插入。
    const mailList = page.locator(".list .scroll");
    await page.evaluate(() => {
      window.pageProbe = window.operations.length;
    });
    await mailList.evaluate((e) => {
      e.scrollTop = 62 * e.querySelector(".row").offsetHeight + 7;
    });
    await page.waitForFunction(() =>
      window.operations
        .slice(window.pageProbe)
        .some((x) => x.op === "list" && x.input.offset === 70),
    );
    await mailList.evaluate((e) => {
      e.scrollTop = 94 * e.querySelector(".row").offsetHeight + 7;
    });
    await page.getByText("测试邮件 94", { exact: true }).waitFor();
    assert.equal(
      await page.evaluate(
        () =>
          window.operations
            .slice(window.pageProbe)
            .filter((x) => x.op === "list" && x.input.offset === 70).length,
      ),
      1,
    );
    await page.evaluate(() => {
      window.newMail = true;
      window.revision++;
    });
    await page.waitForFunction(() => {
      const e = document.querySelector(".list .scroll");
      return (
        e?.scrollTop === 95 * e.querySelector(".row")?.offsetHeight + 7 &&
        e
          .querySelector('[data-mail-index="95"]')
          ?.textContent.includes("测试邮件 94")
      );
    });
    await page.evaluate(() => {
      window.newMail = false;
    });
    await page.locator("[data-folder=Security]").click();
    const sandboxHelp = page.getByRole("button", { name: "沙箱说明" });
    const sandboxInfo = page.getByRole("dialog", { name: "邮件沙箱" });
    await sandboxHelp.click();
    await sandboxInfo.getByText(/空闲 5 秒/).waitFor();
    await capture("sandbox-help");
    await page.keyboard.press("Escape");
    await sandboxInfo.waitFor({ state: "hidden" });
    assert.ok(await sandboxHelp.evaluate((b) => b === document.activeElement));
    await sandboxHelp.click();
    await sandboxInfo.getByRole("button", { name: "关闭" }).click();
    await sandboxInfo.waitFor({ state: "hidden" });
    await page.locator(".security-center article input").check();
    await page.getByText(/标记已知晓/).click();
    await page.waitForFunction(() =>
      window.operations.some(
        (v) =>
          v.op === "security" &&
          v.input.mode === "ack" &&
          v.input.keys[0].owner === "qa" &&
          v.input.keys[0].id === "0",
      ),
    );
    await page.locator("[data-security=content]").click();
    await page.locator(".security-center article [data-permission]").waitFor();
    await capture("security");
    await page.getByText("查看邮件", { exact: true }).click();
    await page.locator(".reader iframe").waitFor();
    await page.getByTitle("返回安全中心").click();
    await page.locator("[data-security=content].active").waitFor();
    await page.locator("[data-folder=Reports]").click();
    const library = page.locator(".reports");
    await library.getByText(/当前筛选范围内暂无报告/).waitFor();
    assert.equal(await library.locator(".report-filters button").count(), 6);
    assert.equal(await library.locator(".graph").count(), 0);
    const oldSize = page.viewportSize();
    await resizeWindow({ width: 1897, height: 1051 });
    await capture("reports");
    const bounds = await library.locator(".report-empty").boundingBox();
    assert.equal(bounds.width, 892);
    await resizeWindow({ width: 800, height: 650 });
    assert.ok(await library.evaluate((e) => e.scrollWidth === e.clientWidth));
    await resizeWindow(oldSize);
    await page.evaluate(() => {
      window.failOnce = true;
    });
    await page.getByTitle("刷新报告").click();
    await library.getByText(/报告读取失败/).waitFor();
    await page.getByTitle("刷新报告").click();
    await library.getByText(/当前筛选范围内暂无报告/).waitFor();
    await library.locator("[data-schedule]").click();
    await page
      .locator(".subnav .active")
      .filter({ hasText: "定时报告" })
      .waitFor();
    await page.locator(".settings-frame .tools button").click();
    await library.locator("[data-generate]").click();
    const plan = page.locator(".report-plan");
    await plan.waitFor();
    await plan.getByText("本次生成 · work@example.com").waitFor();
    assert.ok(await plan.getByRole("checkbox").last().isDisabled());
    await plan.getByRole("checkbox").first().click();
    await plan.getByText("本次生成 · 未选择邮箱").waitFor();
    assert.ok(await plan.locator("[data-confirm]").isDisabled());
    await plan.getByRole("checkbox").first().click();
    await capture("report-plan");
    await plan.locator("[data-confirm]").click();
    await page.waitForFunction(() =>
      window.operations.some(
        ({ op, input }) =>
          op === "report" &&
          input.confirmed &&
          input.owners.join() === "qa" &&
          input.week &&
          input.modelId === "sample",
      ),
    );
    await library.getByText("工作进展", { exact: true }).waitFor();
    assert.ok(await library.locator("[data-source]").last().isDisabled());
    await library.getByTitle("复制报告").waitFor();
    await library.getByTitle("删除报告").waitFor();
    await library.locator("[data-source]").first().click();
    await page.locator(".reader iframe").waitFor();
    await page.getByTitle("返回报告", { exact: true }).click();
    await library.getByText("工作进展", { exact: true }).waitFor();
    await page.getByTitle("返回报告列表").click();
    const cards = library.locator(".report-card");
    assert.equal(await cards.count(), 2);
    await capture("report-history");
    await library.locator("[data-kind=daily]").click();
    assert.equal(await cards.count(), 1);
    await library.locator('[data-range="7"]').click();
    assert.equal(await cards.count(), 0);
    await library.locator('[data-range="30"]').click();
    assert.equal(await cards.count(), 1);
    await page.keyboard.press("Control+k");
    await page.locator(".search input").fill("work@example.com");
    assert.equal(await cards.count(), 1);
    await page.locator(".search input").fill("不存在");
    assert.equal(await cards.count(), 0);
    await page.locator(".search input").fill("交付时间");
    await cards.locator("button").click();
    await library.getByText(/历史报告未记录来源/).waitFor();
    // 取消生成应回到原报告，详情页继续检索应立即切回匹配列表。
    await library.locator("[data-generate]").click();
    await plan.locator("[data-confirm]").waitFor();
    await page.keyboard.press("Escape");
    await library.getByText(/历史报告未记录来源/).waitFor();
    await page.locator(".search input").fill("没有匹配的报告");
    await library.locator(".report-empty").waitFor();
    await page.locator(".search input").fill("交付时间");
    await cards.locator("button").click();
    await library.getByText(/历史报告未记录来源/).waitFor();
    await page.keyboard.press("Escape");
    await library.locator("[data-kind=daily].primary").waitFor();
    // 旧筛选与搜索排除了周报，部分成功时仍应打开新周报并显示审批入口。
    await page.evaluate(() => {
      window.partialReport = true;
    });
    await library.locator("[data-generate]").click();
    await plan.getByText("本次生成 · 已选邮箱（3）").waitFor();
    await plan.getByText(/将按邮箱生成 3 份报告/).waitFor();
    await plan.locator("[data-confirm]").click();
    await library
      .getByText(/已保存 1 份报告.*1 个邮箱失败.*1 份等待审批/)
      .waitFor();
    await library
      .locator(".report-detail")
      .getByText("工作进展", { exact: true })
      .waitFor();
    assert.equal(await page.locator(".search input").inputValue(), "");
    await library.getByRole("button", { name: /待审批/ }).click();
    await page.locator("[data-section=permissions].active").waitFor();
    await page.locator("[data-subpage=approvals].active").waitFor();
    await page.getByText(/周报审批 · third@example.invalid/).waitFor();
    const boxes = page.locator(".ticket input");
    await boxes.nth(0).check();
    assert.equal(await boxes.nth(2).isDisabled(), true);
    await boxes.nth(1).check();
    await capture("selected-approvals");
    await page.getByRole("button", { name: "仅本次允许所选" }).click();
    await page.locator(".ticket").getByText("周报审批 · 其他邮箱").waitFor();
    await page
      .locator(".ticket")
      .getByText("周报审批 · 第二周")
      .waitFor({ state: "detached" });
    assert.deepEqual(
      await page.evaluate(
        () => window.operations.filter((v) => v.op === "approve").at(-1).input,
      ),
      { ids: ["report-pending", "similar"], value: true },
    );
    assert.equal(await boxes.first().isEnabled(), true);
    assert.deepEqual(await page.getByRole("alert").allTextContents(), []);
    await page.evaluate(() => {
      window.partialReport = false;
      window.pendingReports = [];
    });
    await page.locator(".settings-frame .tools button").click();
    await page.getByTitle("返回报告列表").click();
    assert.equal(await cards.count(), 2);
    await page.locator("[data-folder=Inbox]").click();
    await page.locator(".sidebar .primary").click();
    await page.locator(".tiptap").waitFor();
    await capture("compose");
    await page.locator(".composer [title=添加附件]").click();
    const card = page.locator(".composer .attachment-card");
    await card.locator("small").waitFor();
    assert.match(await card.textContent(), /1\.5 K/);
    await capture("draft-file");
    await page.getByText("预览", { exact: true }).click();
    assert.ok(await card.isDisabled());
    await page.getByText("返回编辑", { exact: true }).click();
    await card.click();
    await card.waitFor({ state: "detached" });
    const formatters = page.locator(".format select:enabled");
    assert.equal(await formatters.count(), 3);
    for (const [i, sel] of (await formatters.all()).entries()) {
      const prior = await sel.inputValue();
      await sel.click();
      await page.locator("#owl-choices").waitFor();
      await page.keyboard.press("End");
      await capture(["format-style", "format-font", "format-size"][i]);
      await page.keyboard.press("Escape");
      assert.equal(await sel.inputValue(), prior);
    }
    assert.equal(await page.locator("select#from").count(), 0);
    assert.equal(
      await page.locator("output#from").innerText(),
      "work@example.com",
    );
    const envelope = page.locator(".envelope");
    await envelope.locator("button").click();
    await page.locator("#cc").fill("qa@example.invalid");
    for (const width of [800, 1320]) {
      await resizeWindow({ width, height: 820 });
      const left = await envelope
        .locator(".sender, input")
        .evaluateAll((items) =>
          items.map((v) => v.getBoundingClientRect().left),
        );
      assert.equal(new Set(left).size, 1);
      assert.equal(left.length, 4);
      assert.ok(await page.locator(".composer .mail-badge").count());
      assert.ok(
        await page
          .locator(".compose-scroll")
          .evaluate((el) => el.scrollWidth === el.clientWidth),
      );
    }
    // 表格操作明确增删方向，关闭面板不向草稿插入内容。
    const tools = page.locator(".composer .format");
    await tools.getByText("更多格式", { exact: true }).click();
    await tools.getByTitle("插入表格", { exact: true }).click();
    const tableEditor = page.locator(".table-editor");
    for (const [name, count] of [
      ["添加行", 6],
      ["添加列", 9],
      ["删除末行", 6],
      ["删除末列", 4],
    ]) {
      await tableEditor.getByText(name, { exact: true }).click();
      assert.equal(await tableEditor.locator("input").count(), count);
    }
    await tableEditor.getByTitle("关闭面板").click();
    await tools.getByText("收起格式", { exact: true }).click();
    await page.getByTitle("插入图片", { exact: true }).click();
    const image = page.locator(".inline-picture img");
    await image.evaluate((img) => img.decode());
    await image.hover();
    const handle = page.locator(".resize-picture");
    await handle.hover();
    const grip = await handle.boundingBox();
    const original = await image.getAttribute("width");
    // 抓住图片后按 Esc，编辑器不应关闭或保存预览尺寸。其他指针不能提交。
    await page.mouse.down();
    await page.mouse.move(grip.x + 78, grip.y + 8, { steps: 3 });
    await handle.dispatchEvent("pointerup", { pointerId: 339, button: 0 });
    assert.notEqual(await image.getAttribute("width"), original);
    await page.keyboard.press("Escape");
    await page.mouse.up();
    assert.equal(await image.getAttribute("width"), original);
    await image.hover();
    await handle.hover();
    await page.mouse.down();
    await page.mouse.move(grip.x + 98, grip.y + 8, { steps: 4 });
    await page.mouse.up();
    await page.waitForFunction(() =>
      window.operations.some(
        (v) => v.op === "save" && v.input.blocks[0]?.[0]?.width >= 100,
      ),
    );
    await page.locator(".tiptap").fill("草稿验证");
    await page.waitForFunction(() =>
      window.operations.some(
        (v) => v.op === "save" && v.input.blocks[0][0]?.text === "草稿验证",
      ),
    );
    await page.locator(".composer").getByText("签名", { exact: true }).click();
    await page.getByPlaceholder("签名名称").fill("工作");
    await page.getByText("保存签名", { exact: true }).click();
    await page.waitForFunction(() =>
      window.operations.some(
        (v) =>
          v.op === "stationery" && v.input.signature && v.input.name === "工作",
      ),
    );
    await page.getByText("模板", { exact: true }).click();
    await page.getByText("插入", { exact: true }).click();
    await page
      .locator(".tiptap")
      .getByText("纯文本模板", { exact: false })
      .first()
      .waitFor();
    await page.getByText("Markdown", { exact: true }).click();
    const source = page.getByRole("textbox", { name: "Markdown" });
    await source.fill(
      '**Markdown** <img src="https://example.invalid/preview">',
    );
    await page.getByText("预览", { exact: true }).click();
    await page.locator(".composer article strong").waitFor();
    assert.equal(await page.locator(".composer article img").count(), 0);
    await page.locator(".composer .tools > button:last-child").click();
    await page.waitForFunction(() =>
      window.operations.some(
        (v) =>
          v.op === "save" &&
          v.input.markdown?.startsWith("**Markdown**") &&
          v.input.finish,
      ),
    );
    await page.locator(".composer").waitFor({ state: "detached" });
    const { checkComposition } = await import("./checks/composition.mjs");
    await checkComposition(page, capture);
    await page.locator(".top summary .lucide-palette").click();
    await page.locator("[data-skin=violet]").click();
    await page
      .locator("[data-skin=violet][aria-pressed=true]")
      .waitFor({ state: "attached" });
    assert.equal(await page.locator(".settings-frame").count(), 0);
    await page.locator(".skin-menu summary").click();
    await page.locator(".skin-menu .popover").waitFor();
    await page.locator(".list").dispatchEvent("scroll");
    const skinMenu = page.locator(".skin-menu[open] .popover");
    assert.ok(await skinMenu.isVisible());
    assert.ok((await skinMenu.locator(".skin-sample").count()) >= 6);
    const samples = await skinMenu
      .locator(".skin-sample")
      .evaluateAll((items) =>
        items.map((item) => getComputedStyle(item).backgroundImage),
      );
    assert.ok(new Set(samples).size >= 5);
    const popup = await skinMenu.boundingBox();
    const summary = await page.locator(".skin-menu summary").boundingBox();
    assert.ok(popup.y >= summary.y + summary.height && popup.x >= 5);
    await capture("skin-options");
    await page.locator(".skin-settings").click();
    await page.locator(".chosen").getByText("曜夜紫").waitFor();
    const background = async (selector) =>
      page
        .locator(selector)
        .first()
        .evaluate((el) => getComputedStyle(el).backgroundColor);
    assert.equal(await background(".settingsNav .active"), "rgb(64, 47, 96)");
    await page.getByText("夜枭黑", { exact: true }).click();
    await page.locator(".chosen").getByText("夜枭黑").waitFor();
    assert.equal(await background(".settings-frame"), "rgb(29, 32, 37)");
    assert.equal(await background(".settingsNav"), "rgb(20, 22, 25)");
    assert.equal(await background(".settingsNav .active"), "rgb(35, 54, 75)");
    await page.locator(".top .lucide-sparkles").click();
    const guide = page.locator(".guide-body");
    await guide.getByText("本地指南 · 外观").waitFor();
    // 切换页签只改变助手内容，设置问题和邮件问题互不覆盖、互不提交。
    const panelTab = (id) => page.locator(".ai-tabs [data-panel=" + id + "]");
    const tabs = page.locator(".assistant .ai-tabs button");
    const previousSize = page.viewportSize();
    const initialRequests = await page.evaluate(
      () => window.operations.filter((x) => x.op === "ask").length,
    );
    for (const width of [1320, 1140, 800]) {
      await resizeWindow({ width, height: 820 });
      await page.evaluate(
        () =>
          new Promise((r) =>
            requestAnimationFrame(() => requestAnimationFrame(() => r())),
          ),
      );
      const metrics = await tabs.evaluateAll((items) =>
        items.map((el) => [
          el.dataset.panel,
          el.getBoundingClientRect().top,
          !!el.querySelector("svg"),
          el.ariaPressed,
        ]),
      );
      assert.deepEqual(
        metrics.map((v) => v[0]),
        ["chat", "history", "tools", "guide"],
      );
      assert.ok(metrics.every((v) => v[1] === metrics[0][1] && v[2]));
      assert.deepEqual(
        metrics.map((v) => v[3]),
        ["false", "false", "false", "true"],
      );
      for (const selector of [
        ".ai-tabs",
        ".assistant-head",
        ".assistant .tools",
      ]) {
        assert.ok(
          await page
            .locator(selector)
            .evaluate((el) => el.scrollWidth <= el.clientWidth + 1),
          selector + " " + width,
        );
      }
      if (width === 800) await capture("guide-bottom");
    }
    await resizeWindow(previousSize);
    await page.locator(".guide-form input").fill("跨页未发送问题");
    await panelTab("chat").click();
    await page
      .locator(".assistant form:not(.guide-form) input")
      .fill("邮件问题草稿");
    await capture("settings-chat");
    await page.locator("[data-assistant-model]").click();
    await page.locator("#owl-choices").getByText("管理 API Key…").waitFor();
    await capture("assistant-model");
    await page.keyboard.press("Escape");
    await panelTab("history").click();
    await checkHistoryNavigation(page);
    await page.locator(".assistant input[type=search]:focus").waitFor();
    await panelTab("tools").click();
    await page.locator(".toolbox").waitFor();
    assert.equal(await page.locator(".assistant form:visible").count(), 0);
    await panelTab("chat").click();
    assert.equal(
      await page.locator(".assistant form:visible input").inputValue(),
      "邮件问题草稿",
    );
    await panelTab("guide").click();
    assert.equal(
      await page.locator(".guide-form input:focus").inputValue(),
      "跨页未发送问题",
    );
    assert.equal(
      await page.evaluate(
        () => window.operations.filter((x) => x.op === "ask").length,
      ),
      initialRequests,
    );
    const beforeAsk = await page.evaluate(
      () => window.operations.filter((v) => v.op === "ask").length,
    );
    await page.locator("[data-section=ai]").click();
    await page.locator("[data-subpage=translation]").click();
    await guide.getByText("本地指南 · 翻译").waitFor();
    assert.equal(
      await page.locator(".guide-form input").inputValue(),
      "跨页未发送问题",
    );
    await capture("settings-guide");
    await guide.locator(".guide-title").click();
    const askHelp = page.locator(".guide-form input");
    assert.equal(await askHelp.inputValue(), "在哪里调整译文？");
    await askHelp.fill("无匹配");
    await askHelp.press("Enter");
    await guide.getByText(/没有找到/).waitFor();
    assert.equal(
      await page.evaluate(
        () => window.operations.filter((v) => v.op === "ask").length,
      ),
      beforeAsk,
    );
    await guide.getByText("返回推荐").click();
    await askHelp.fill("翻译风格");
    await page.locator(".guide-form .primary").click();
    await guide.locator(".guide-response").waitFor();
    await page.evaluate(() => {
      window.deferGuide = true;
    });
    await page.locator(".guide-form .primary").click();
    await guide.getByText("正在询问 AI…").waitFor();
    await page.keyboard.press("Escape");
    await page.waitForFunction(() =>
      window.operations.some((v) => v.op === "stopGuide"),
    );
    await guide.getByText("本地指南 · 翻译").waitFor();
    assert.equal(await askHelp.inputValue(), "翻译风格");
    assert.equal(await guide.locator(".guide-response").count(), 0);
    await page.evaluate(() => {
      window.deferGuide = false;
    });
    const guideRequest = await page.evaluate(
      () => window.operations.filter((v) => v.op === "ask").at(-1).input,
    );
    assert.equal(guideRequest.topic, "translation");
    for (const field of ["mail", "mails", "session", "permit"])
      assert.ok(!guideRequest[field]);
    await page.locator(".assistant:visible .tools button").last().click();
    await checkSettings(page, capture);
    await checkPopulated(page, capture);
    await page.locator("[data-section=notifications]").click();
    await capture("notifications");
    await page.locator("[data-notice=mail]").click();
    await page.waitForFunction(() =>
      window.operations.some(
        (v) => v.op === "settings" && v.input.value?.mail === false,
      ),
    );
    // 模拟宿主只核对操作意图，测试不会发起真实 OAuth、拨号、投递或清库。
    await page.getByText("代理设置", { exact: true }).click();
    await page.locator("[data-proxy-mode=Vpn]").click();
    assert.ok(await page.locator("[data-proxy-account]").first().isDisabled());
    await page.locator("[data-proxy-mode=Socks5]").click();
    await page.getByPlaceholder("127.0.0.1:7890").fill("127.0.0.1:1080");
    await page.getByRole("checkbox", { name: "work@example.com" }).check();
    await capture("proxy");
    await page.locator("[data-proxy-save]").click();
    await page.waitForFunction(() =>
      window.operations.some(
        ({ op, input }) =>
          op === "account" &&
          input.action === "network" &&
          input.mode === "Socks5" &&
          input.selected.join() === "qa",
      ),
    );
    await page.waitForFunction(() =>
      window.operations
        .slice(
          window.operations.findLastIndex(
            ({ op, input }) => op === "account" && input.action === "network",
          ) + 1,
        )
        .some(({ op }) => op === "initial"),
    );
    await page
      .locator(".proxy-form [role=status]")
      .filter({ hasText: "已保存" })
      .waitFor();
    assert.equal(await page.locator("[data-proxy-reset]").count(), 0);
    await page.getByText("本地存储", { exact: true }).click();
    await page.locator("[data-category=mail] button").click();
    await page.getByText("手动清理", { exact: true }).click();
    await capture("manual");
    assert.ok(
      await page.getByText("清空本地邮件", { exact: true }).isDisabled(),
    );
    await page.getByText("邮件自动化", { exact: true }).click();
    await page.locator("[data-rule=quadrant]").waitFor();
    assert.equal(await page.locator(".settings .rule-line").count(), 6);
    assert.equal(await page.locator("[data-rule=spam]").count(), 0);
    assert.equal(await background("[data-section=rules]"), "rgb(35, 54, 75)");
    await capture("rules");
    await page.locator("[data-rule-link=safety]").click();
    await page.locator("[data-stage=junk] [data-rule=spam]").waitFor();
    assert.ok(
      await page.getByRole("switch", { name: "垃圾邮件过滤" }).isChecked(),
    );
    await page.mouse.move(2, 2);
    assert.equal(
      await background(".rule-line [role=switch]:checked"),
      "rgb(148, 201, 255)",
    );
    assert.equal(
      await background(".rule-line [role=switch]:not(:checked)"),
      "rgb(116, 124, 134)",
    );
    assert.equal(await background(".settings .panel"), "rgb(25, 27, 31)");
    assert.equal(await background("[data-section=safety]"), "rgb(35, 54, 75)");
    await page.locator("[data-rule-permission=spam]").click();
    await page.locator("[data-rule-cap=mail_read] [data-mode=ask]").click();
    await capture("rule-permission");
    assert.ok(await page.locator("[data-save-rules]").isEnabled());
    await page
      .locator(".rule-save")
      .getByText("撤销更改", { exact: true })
      .click();
    await page.locator("[data-save-rules]").waitFor({ state: "detached" });
    await page.locator("[data-rule-link=rules]").click();
    await page.locator("[data-rule=quadrant]").waitFor();
    const scopeMenu = page.locator(".rule-line").last();
    await scopeMenu.locator(".rule-scope").click();
    await scopeMenu.locator(".scope-list").waitFor();
    await scopeMenu.locator(".rule-scope").press("ArrowDown");
    assert.ok(
      await scopeMenu
        .locator(".scope-list button")
        .first()
        .evaluate((el) => el === document.activeElement),
    );
    await capture("rule-accounts");
    await page.keyboard.press("Escape");
    assert.equal(await scopeMenu.locator(".scope-list").count(), 0);
    await page.getByText("定时报告", { exact: true }).click();
    assert.equal(await page.locator("input[data-time]").count(), 2);
    await capture("report-schedule");
    const weeklyTime = page.locator("input[data-time]").last();
    assert.equal(await weeklyTime.inputValue(), "17:00");
    await page.locator(".rule-line select").last().selectOption("-2");
    assert.ok(await page.locator(".weekdays button").nth(4).isDisabled());
    await page.locator(".weekdays button").first().click();
    await page.locator(".weekdays .primary").click();
    assert.ok(await page.locator("[data-save-rules]").isEnabled());
    await page.getByText("撤销更改", { exact: true }).click();
    await page.locator("[data-save-rules]:disabled").waitFor();
    await page.getByText("执行策略", { exact: true }).click();
    await page.getByText("失败重试", { exact: true }).waitFor();
    await capture("policy");
    assert.equal(await page.locator(".rule-line").count(), 2);
    await page.locator("[data-section=activity]").click();
    await page.locator(".activity-results details").first().waitFor();
    await resizeWindow({ width: 800, height: 500 });
    const resultList = page.locator(".activity-results");
    const searchField = page.locator(".activity-filters input");
    await resultList.focus();
    const position = await searchField.boundingBox();
    await resultList.evaluate((el) => (el.scrollTop = el.scrollHeight));
    assert.ok(
      await resultList.evaluate(
        (el) => el.scrollTop > 0 && el.clientHeight >= 100,
      ),
    );
    assert.deepEqual(await searchField.boundingBox(), position);
    await searchField.fill("SYNC-01");
    assert.equal(await resultList.evaluate((el) => el.scrollTop), 0);
    await searchField.fill("");
    await resizeWindow({ width: 1320, height: 820 });
    await page.locator("[data-subpage=logs]").click();
    await page.locator(".activity details").first().waitFor();
    const range = page.locator(".activity select").first();
    await range.click();
    await page
      .locator("#owl-choices")
      .getByText("近 7 天", { exact: true })
      .click();
    assert.equal(await page.locator(".activity details").count(), 1);
    await page.locator(".activity input").fill("不存在的诊断记录");
    assert.ok(await page.locator(".activity button.outline").isDisabled());
    await page.locator("[data-reset-filters]").click();
    assert.equal(await page.locator(".activity details").count(), 2);
    await range.selectOption("7");
    assert.equal(await page.locator(".activity details").count(), 1);
    await page.locator(".activity summary").click();
    await capture("activity");
    await page.locator(".activity button.outline").click();
    await page.waitForFunction(() =>
      window.operations.some(
        ({ op, input }) =>
          op === "settings" &&
          input.action === "exportLogs" &&
          input.ids.join() === "1",
      ),
    );
    await page.locator("[data-section=credentials]").click();
    await page.getByText("刷新状态", { exact: true }).click();
    await page.locator(".no-credentials").waitFor();
    await capture("credentials");
    await page.evaluate(() => (window.credentialSamples = true));
    await page.getByText("刷新状态", { exact: true }).click();
    await page.getByText("归档连接", { exact: true }).waitFor();
    await capture("credentials-full");
    assert.equal(
      await page.getByText("迁移历史凭据", { exact: true }).count(),
      2,
    );
    await checkProtection(page, capture);
    await resizeWindow({ width: 1320, height: 1020 });
    await page.locator("[data-section=about]").click();
    // 对照 1.0.6 的内容列，允许 WebKit 和 Chromium 有亚像素取整差异。
    const rect = (selector) => page.locator(selector).boundingBox();
    const centered = (a, b) =>
      assert.ok(Math.abs(a.x + a.width / 2 - b.x - b.width / 2) <= 1);
    const nav = await page.locator("[data-section]").evaluateAll((items) =>
      items.map((item) => {
        const icon = item.querySelector("svg").getBoundingClientRect();
        const text = item.querySelector("span").getBoundingClientRect();
        return [icon.x, icon.width, text.x, item.offsetHeight];
      }),
    );
    assert.equal(nav.length, 12);
    assert.ok(
      nav.every(
        ([x, size, label, height]) =>
          x === nav[0][0] &&
          size === 16 &&
          label === nav[0][2] &&
          height === 38,
      ),
    );
    const logo = await page.locator(".about-panel img").boundingBox();
    const column = await rect(".version-check");
    assert.equal(column.width, 820);
    centered(logo, column);
    const check = await rect(".version-check .outline");
    assert.ok(
      Math.abs(column.x + column.width - check.x - check.width - 11) <= 1,
    );
    assert.equal(logo.width, 92);
    assert.equal(logo.height, 92);
    assert.equal(await page.locator(".version-check button").count(), 2);
    await capture("about");
    await page.locator("[data-section=storage]").click();
    await page.locator(".usage-overview").waitFor();
    const overview = await rect(".usage-overview");
    assert.equal(overview.width, column.width);
    centered(overview, column);
    const rowTops = await page
      .locator(".usage-row")
      .evaluateAll((rows) =>
        rows.map((row) => row.getBoundingClientRect().top),
      );
    assert.ok(
      rowTops.slice(1).every((y, i) => Math.abs(y - rowTops[i] - 34) <= 1),
    );
    assert.equal(await page.locator(".usage-row").count(), 13);
    assert.equal(await page.locator(".settings .subnav button").count(), 4);
    assert.equal(
      await page.locator(".usage-meter").evaluate((el) => el.clientHeight),
      10,
    );
    assert.ok(
      await page.locator("[data-category=orphans] button").isDisabled(),
    );
    assert.ok(await page.locator("[data-disposable]").isEnabled());
    await capture("storage");
    await page.locator("[data-subpage=location]").click();
    assert.equal(await page.locator(".storage-paths code").count(), 2);
    const paths = await rect(".storage-paths");
    assert.equal(paths.width, column.width);
    centered(paths, column);
    centered(await rect(".storage-paths > button"), column);
    await capture("location");
    await page.locator("[data-section=accounts]").click();
    await page.locator("[data-account-menu] summary").first().click();
    await page.locator("[data-account-menu][open]").waitFor();
    const menu = page.locator("[data-account-menu][open]");
    assert.equal(await menu.locator("button").count(), 6);
    await capture("account-actions");
    await menu.locator("summary").press("End");
    assert.match(await menu.locator(":focus").innerText(), /移除邮箱/);
    await page.keyboard.press("Escape");
    assert.equal(await menu.count(), 0);
    await page
      .locator(".settings")
      .getByText("应用配置", { exact: true })
      .click();
    await page.locator("[data-use-application]").first().click();
    await capture("application-list");
    // 当前表单使用第一组配置，移除第二组时必须按第二行的 ID 和租户操作。
    await page.locator("[data-forget-application]").nth(1).click();
    const removal = await page.evaluate(
      () =>
        window.operations.find(
          (v) => v.input?.action === "template" && v.input.remove,
        )?.input,
    );
    assert.equal(removal.client, "99999999-8888-4777-8666-555555555555");
    assert.equal(removal.tenant, "directory");
    assert.equal(removal.directory, "aabbccdd-eeee-4777-8555-aaaabbbbcccc");
    await page.locator(".account-heading button").first().click();
    await page.getByText("添加邮箱", { exact: true }).click();
    await page.locator(".address-probe input:focus").waitFor();
    const address = await rect(".address-probe input");
    const lookup = await rect(".address-probe button");
    assert.equal(address.height, 34);
    assert.equal(lookup.height, address.height);
    assert.ok(Math.abs(address.y - lookup.y) <= 1);
    const route = await rect("[data-account-route]");
    assert.ok(
      Math.abs(route.x + route.width - column.x - column.width + 11) <= 1,
    );
    const providerCards = page.locator(".provider-grid button");
    assert.equal(await providerCards.count(), 12);
    await page
      .locator(".provider-grid img")
      .evaluateAll((imgs) => Promise.all(imgs.map((img) => img.decode())));
    assert.ok(
      await providerCards.evaluateAll((elements) =>
        elements.every(
          (el) =>
            el.offsetHeight === 58 &&
            el.querySelector("img").offsetWidth === 28 &&
            el.querySelector("small").scrollWidth <=
              el.querySelector("small").clientWidth + 1,
        ),
      ),
    );
    assert.equal(
      await providerCards.evaluateAll(
        (items) => new Set(items.map((e) => e.offsetTop)).size,
      ),
      3,
    );
    await capture("account");
    await resizeWindow({ width: 800, height: 780 });
    await capture("account-narrow");
    assert.equal(
      await providerCards.evaluateAll(
        (items) => new Set(items.map((e) => e.offsetTop)).size,
      ),
      6,
    );
    assert.ok(
      await page
        .locator(".settings")
        .evaluate((el) => el.scrollWidth <= el.clientWidth),
    );
    await resizeWindow({ width: 1320, height: 1020 });
    await page.locator(".address-probe input").fill("example@msn.com");
    await page.locator(".address-probe img").waitFor();
    await page.locator("[data-account-route]").click();
    await page.locator("#owl-choices").waitFor();
    await capture("route-menu");
    await page
      .locator("#owl-choices")
      .getByText("SOCKS5", { exact: true })
      .click();
    await page.getByPlaceholder("127.0.0.1:7890").fill("127.0.0.1:1088");
    await capture("account-proxy");
    await page.locator("[data-account-route]").selectOption("Direct");
    await page.locator(".address-probe button").click();
    const microsoft = page.getByText("使用 Microsoft 登录", { exact: true });
    assert.ok(await microsoft.isEnabled());
    await capture("msa");
    await page.locator("[data-change-provider]").click();
    await page.locator("[data-provider=m365]").click();
    assert.ok(await microsoft.isEnabled());
    await page.getByText("设备码登录", { exact: true }).waitFor();
    await capture("m365");
    assert.equal(
      await page.evaluate(() =>
        window.operations.some(
          ({ op, input }) =>
            op === "authorize" ||
            op === "send" ||
            input.action === "eraseLocal",
        ),
      ),
      false,
    );
    await page.evaluate(() => {
      window.cancelFixture = true;
    });
    await microsoft.click();
    await page.waitForFunction(() =>
      window.operations.some((v) => v.op === "authorize"),
    );
    await page.locator("[data-change-provider]").click();
    await page.locator("[data-provider=icloud]").click();
    const loginEmail = page.locator(".login-field input[type=email]");
    await loginEmail.fill("WORK@example.com");
    await page.locator("[data-renew-existing]").waitFor();
    assert.equal(
      await page.locator(".login-field input[type=password]").count(),
      0,
    );
    await capture("duplicate-account");
    await loginEmail.fill("");
    assert.equal(
      await page.locator("[data-edit-servers]").getAttribute("aria-expanded"),
      "false",
    );
    await capture("icloud");
    await page.keyboard.press("Enter");
    assert.ok(
      await page
        .locator(".login-field input[type=password]")
        .evaluate((el) => el === document.activeElement),
    );
    await resizeWindow({ width: 800, height: 760 });
    await capture("narrow-icloud");
    assert.ok(
      await page
        .locator(".settings")
        .evaluate((el) => el.scrollWidth <= el.clientWidth),
    );
    await page.locator("[data-edit-servers]").click();
    await page
      .getByRole("button", { name: "测试 IMAP 连接", exact: true })
      .waitFor();
    await page
      .getByRole("button", { name: "测试 SMTP 连接", exact: true })
      .waitFor();
    assert.equal(
      await page.locator("input[placeholder*=imap]").inputValue(),
      "imap.mail.me.com:993",
    );
    const fields = page.locator(".login-field input");
    assert.equal(
      await fields.evaluateAll(
        (nodes) => new Set(nodes.map((n) => n.offsetLeft)).size,
      ),
      1,
    );
    await capture("narrow-icloud-expanded");
    assert.ok(
      await page
        .locator(".settings")
        .evaluate((el) => el.scrollWidth <= el.clientWidth),
    );
    await resizeWindow({ width: 1320, height: 1020 });
    await capture("icloud-expanded");
    await page.locator(".top .lucide-sparkles").click();
    await page
      .locator(".guide-body")
      .getByText("本地指南 · 添加邮箱")
      .waitFor();
    await page
      .locator(".guide-body .banner")
      .getByText(/iCloud/)
      .waitFor();
    assert.equal(await page.locator(".guide-title").count(), 3);
    assert.match(
      await page.locator(".guide-title").first().innerText(),
      /iCloud/,
    );
    await capture("account-guide");
    await page.locator(".top .lucide-sparkles").click();
    await page.evaluate(() => {
      window.noPaste = true;
    });
    await page.locator("[data-paste-secret]").click();
    await page.getByText("请在授权码输入框中使用系统粘贴快捷键。").waitFor();
    await page.evaluate(() => {
      window.noPaste = false;
      window.pasteSample = "a\nb";
    });
    await page.locator("[data-paste-secret]").click();
    await page.getByText("请复制单行授权码").waitFor();
    assert.equal(
      await page.locator(".login-field input[type=password]").inputValue(),
      "",
    );
    await page.evaluate(() => {
      window.pasteSample = null;
    });
    await page.locator("[data-paste-secret]").click();
    assert.equal(
      await page.locator(".login-field input[type=password]").inputValue(),
      "qa-test-code",
    );
    await page.locator("[data-change-provider]").click();
    await page.locator("[data-provider=qq]").click();
    assert.equal(
      await page.locator(".login-field input[type=password]").inputValue(),
      "",
    );
    assert.equal(await page.getByText("已取消登录").count(), 0);
    assert.deepEqual(await page.getByRole("alert").allTextContents(), []);
    await page.locator("[data-change-provider]").click();
    await page.getByText("手动配置 IMAP / SMTP", { exact: true }).click();
    for (const [label, name] of [
      ["图案", "account-icons"],
      ["图标颜色", "account-colors"],
    ]) {
      const s = page.getByLabel(label, { exact: true });
      await s.click();
      await page.locator("#owl-choices .mail-badge").first().waitFor();
      assert.equal(await page.locator("#owl-choices .mail-badge").count(), 10);
      await capture(name);
      await page.keyboard.press("Escape");
    }
    await checkAccounts(page, capture);
    // 三种列表反馈和失败后的恢复必须独立可操作，避免混用空结果和读取失败。
    await page.locator(".settings-frame>.tools button").click();
    await page.locator("[data-folder=Inbox]").click();
    const searchBox = page.locator(".top .search input");
    await searchBox.fill("QA-empty");
    await page.locator(".list .empty-state button").waitFor();
    await capture("list-empty");
    await page.locator(".top .search button").click();
    assert.equal(await searchBox.inputValue(), "");
    assert.ok(await searchBox.evaluate((el) => el === document.activeElement));
    await page.locator(".list .row").first().waitFor();
    // 有旧数据时保留列表，只有空列表开始读取时才显示整栏加载提示。
    await searchBox.fill("QA-empty");
    await page.locator(".list .empty-state button").waitFor();
    await searchBox.fill("QA-retry");
    await page.locator(".list [aria-busy=true] [role=status]").waitFor();
    await capture("list-busy");
    await page.evaluate(() => window.releaseList());
    await page.locator(".list-feedback").waitFor();
    await capture("list-error");
    await page.locator(".list-feedback button").click();
    await page.locator(".list .row").first().waitFor();
    assert.equal(await page.locator(".list-feedback").count(), 0);
    assert.equal(await searchBox.inputValue(), "QA-retry");
    await page.emulateMedia({ reducedMotion: "reduce" });
    await page.keyboard.press("Control+,");
    await page.locator(".settingsNav").waitFor();
    await page.locator("[data-section=safety]").click();
    await page.locator(".settings .rule-line").first().waitFor();
    assert.equal(
      await page
        .locator(".settings-heading")
        .evaluate((e) => getComputedStyle(e).animationName),
      "none",
    );
    // 配置读取失败时允许重读，禁止重放任何保存或审批命令。
    await page.evaluate(() => {
      window.simulateKeyFailure = true;
      window.operations.length = 0;
    });
    await page.locator("[data-section=ai]").click();
    await page.locator(".read-failure button").waitFor();
    await capture("key-error");
    await page.locator(".read-failure button").click();
    await page.locator(".settings .primary").first().waitFor();
    assert.equal(await page.locator(".read-failure").count(), 0);
    assert.equal(
      await page.evaluate(
        () => window.operations.filter((v) => v.op === "settings").length,
      ),
      0,
    );
    // WebKit 下另查 macOS 标题栏布局。这里只改变模拟平台，不替代原生宿主验收。
    if (engine.name() === "webkit") {
      await page.goto(server.resolvedUrls.local[0] + "?mac-layout");
      await page.locator(".top.overlay").waitFor();
      assert.equal(await page.locator(".top .caption").count(), 0);
      await page.locator(".list .row").first().click();
      await page.locator(".reader iframe").first().waitFor();
      await page.locator(".top > button .lucide-sparkles").click();
      await page.locator(".assistant").waitFor();
      if (process.env.OWL_PREVIEW)
        await page.screenshot({ path: "../target/design-webkit-inbox.png" });
      await page.locator(".top > button .lucide-settings").click();
      await page.locator("[data-section=safety]").click();
      await page.locator(".rule-line").first().waitFor();
      if (process.env.OWL_PREVIEW)
        await page.screenshot({ path: "../target/design-webkit-safety.png" });
    }
    assert.deepEqual(bad, []);
  });
