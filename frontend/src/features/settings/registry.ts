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
import { t } from "../../bridge";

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
      category: t("邮箱与智能", "Mail and AI"),
      id: "accounts",
      title: t("邮箱管理", "Accounts"),
      icon: Mail,
    },
    {
      id: "ai",
      title: t("AI 助手", "AI assistant"),
      icon: Sparkles,
      tabs: {
        ai: t("API Key 管理", "API keys"),
        translation: t("翻译", "Translation"),
        usage: t("用量与限额", "Usage and limits"),
        calls: t("调用日志", "Calls"),
      },
    },
    { id: "rules", title: t("邮件自动化", "Automation"), icon: Workflow },
    {
      category: t("权限与数据", "Access and data"),
      id: "permissions",
      title: t("权限管理", "Permissions"),
      icon: ShieldCheck,
      tabs: {
        permissions: t("操作权限", "Operations"),
        data: t("数据访问", "Access"),
        privacy: t("数据保护", "Protection"),
        check: t("权限检查", "Check"),
        approvals: t("审批记录", "Approvals"),
        execution: t("执行记录", "Execution"),
      },
    },
    { id: "credentials", title: t("凭据安全", "Credentials"), icon: KeyRound },
    {
      id: "storage",
      title: t("本地存储", "Storage"),
      icon: HardDrive,
      tabs: {
        storage: t("存储概览", "Overview"),
        mailboxes: t("邮箱缓存", "Cache"),
        auto: t("自动清理", "Maintenance"),
        location: t("存储位置", "Location"),
      },
    },
    {
      id: "safety",
      title: t("安全防护", "Content security"),
      icon: ShieldAlert,
    },
    {
      category: t("系统", "System"),
      id: "notifications",
      title: t("通知管理", "Notifications"),
      icon: Bell,
    },
    { id: "proxy", title: t("代理设置", "Proxy"), icon: Globe },
    { id: "appearance", title: t("外观", "Appearance"), icon: Palette },
    {
      id: "activity",
      title: t("活动记录", "Activity"),
      icon: ScrollText,
      tabs: {
        all: t("全部", "All"),
        runs: t("任务", "Tasks"),
        audit: t("权限", "Access"),
        calls: t("模型调用", "Calls"),
        logs: t("运行日志", "Runtime"),
      },
    },
    { id: "about", title: t("关于 Owl", "About Owl"), icon: Info },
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

// 这些稳定主题名由宿主的本地知识库识别，与界面语言无关。
const helpTopics: Record<string, string> = {
  translation: "翻译",
  usage: "用量与限额",
  calls: "调用明细",
  retention: "自动清理",
  auto: "自动清理",
  mailboxes: "各邮箱占用",
  manual: "各邮箱占用",
  location: "更改位置",
};
export function helpTopic(page: string, section: string) {
  return page === "activity" ? "活动记录" : (helpTopics[section] ?? "");
}
