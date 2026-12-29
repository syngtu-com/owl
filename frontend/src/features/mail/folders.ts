// 收件箱和工作区稳定标识与本地化名称。@author Andersen
import { computed } from "vue";
import { msg, type Row } from "../../bridge";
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
// 判断实际邮件而非当前视图，搜索结果和已删除中的垃圾邮件也须限制操作。
export function isJunk(row: Row) {
  return row.folder === "Spam" || row.junk === true;
}
export const folders = computed(
  () =>
    [
      ["Inbox", msg("ui.common.inbox"), Inbox],
      ["Drafts", msg("ui.mail.drafts"), FilePenLine],
      ["Sent", msg("ui.common.sent"), Send],
      ["Archive", msg("ui.common.archive"), Archive],
      ["Trash", msg("ui.mail.trash"), Trash2],
      ["Starred", msg("ui.mail.starred2"), Star],
      ["Unread", msg("ui.common.unread"), Mail],
      ["Files", msg("ui.mail.attachments3"), Paperclip],
      ["Spam", msg("ui.mail.junk"), MailWarning],
      ["Security", msg("ui.common.security"), ShieldCheck],
      ["Tasks", msg("ui.common.tasks"), ListChecks],
      ["Reports", msg("ui.common.reports"), FileText],
    ] as const,
);
