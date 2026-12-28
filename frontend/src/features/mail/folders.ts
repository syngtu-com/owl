// 收件箱和工作区稳定标识与本地化名称。@author Andersen
import { computed } from "vue";
import { t } from "../../bridge";
import {
  Inbox,
  FilePenLine,
  Send,
  Archive,
  Trash2,
  Star,
  Mail,
  Paperclip,
  MailWarning,
  ShieldCheck,
  ListChecks,
  FileText,
} from "lucide-vue-next";
export const folders = computed(
  () =>
    [
      ["Inbox", t("收件箱", "Inbox"), Inbox],
      ["Drafts", t("草稿箱", "Drafts"), FilePenLine],
      ["Sent", t("已发送", "Sent"), Send],
      ["Archive", t("归档", "Archive"), Archive],
      ["Trash", t("已删除", "Trash"), Trash2],
      ["Starred", t("星标邮件", "Starred"), Star],
      ["Unread", t("未读邮件", "Unread"), Mail],
      ["Files", t("带附件", "Attachments"), Paperclip],
      ["Spam", t("垃圾箱", "Junk"), MailWarning],
      ["Security", t("安全中心", "Security"), ShieldCheck],
      ["Tasks", t("待办事项", "Tasks"), ListChecks],
      ["Reports", t("智能报告", "Reports"), FileText],
    ] as const,
);
