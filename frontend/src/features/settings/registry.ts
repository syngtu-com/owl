// 设置入口、默认子页、文案与指南的稳定映射。只注册本地页面，不接受外部组件。@author Andersen
import {
  Mail,
  Sparkles,
  Workflow,
  ShieldCheck,
  KeyRound,
  HardDrive,
  ShieldAlert,
  Bell,
  Globe,
  Palette,
  ScrollText,
  Info,
  type LucideIcon,
} from "lucide-vue-next";
import { msg } from "../../bridge";

// 子页键与原生窗口、指南和回归测试保持一致。第一个键为默认子页。
export type SettingsPage = {
  id: string;
  title: string;
  icon: LucideIcon;
  category?: string;
  tabs?: Record<string, string>;
};

// 在 computed 中求值，切换语言时重建文字，不重建页面编辑器。
export function settingsPages(): SettingsPage[] {
  return [
    {
      category: msg("ui.settings.mailAndAi"),
      id: "accounts",
      title: msg("ui.common.accounts"),
      icon: Mail,
    },
    {
      id: "ai",
      title: msg("assistant.title"),
      icon: Sparkles,
      tabs: {
        ai: msg("ui.settings.apiKeys2"),
        translation: msg("ui.settings.translation"),
        usage: msg("ui.settings.usageAndLimits"),
        calls: msg("ui.settings.calls2"),
      },
    },
    { id: "rules", title: msg("ui.common.automation"), icon: Workflow },
    {
      category: msg("ui.settings.accessAndData"),
      id: "permissions",
      title: msg("ui.common.permissions"),
      icon: ShieldCheck,
      tabs: {
        permissions: msg("ui.settings.operations"),
        data: msg("ui.settings.access"),
        privacy: msg("ui.settings.protection"),
        check: msg("ui.settings.check"),
        approvals: msg("ui.common.approvals"),
        execution: msg("ui.settings.execution"),
      },
    },
    {
      id: "credentials",
      title: msg("ui.settings.credentials"),
      icon: KeyRound,
    },
    {
      id: "storage",
      title: msg("ui.settings.storage"),
      icon: HardDrive,
      tabs: {
        storage: msg("ui.settings.overview"),
        mailboxes: msg("ui.settings.cache"),
        auto: msg("ui.settings.maintenance"),
        location: msg("ui.settings.location"),
      },
    },
    {
      id: "safety",
      title: msg("ui.common.contentSecurity"),
      icon: ShieldAlert,
    },
    {
      category: msg("ui.common.system"),
      id: "notifications",
      title: msg("ui.settings.notifications"),
      icon: Bell,
    },
    { id: "proxy", title: msg("ui.settings.proxy"), icon: Globe },
    { id: "appearance", title: msg("settings.appearance"), icon: Palette },
    {
      id: "activity",
      title: msg("ui.settings.activity"),
      icon: ScrollText,
      tabs: {
        all: msg("ui.common.all"),
        runs: msg("ui.settings.tasks"),
        audit: msg("ui.common.access"),
        calls: msg("ui.settings.calls3"),
        logs: msg("ui.settings.runtime"),
      },
    },
    { id: "about", title: msg("ui.settings.aboutOwl"), icon: Info },
  ];
}

// 工作区直达时不能沿用其他页面的标签。未提供子页的单页以页面键作为内容标识。
export function defaultSection(page: SettingsPage, section?: string) {
  const tabs = page.tabs;
  if (!tabs) return page.id;
  return section && Object.hasOwn(tabs, section)
    ? section
    : Object.keys(tabs)[0];
}

// 只传递稳定主题编号。历史主题名仅由原生兼容入口识别。
export function helpTopic(page: string, section: string) {
  if (page === "activity") return page;
  if (section === "retention" || section === "auto") return "auto";
  if (section === "manual") return "mailboxes";
  return ["translation", "usage", "calls", "mailboxes", "location"].includes(
    section,
  )
    ? section
    : "";
}
