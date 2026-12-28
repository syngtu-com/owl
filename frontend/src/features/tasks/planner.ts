// 邮件、任务和编辑器共用的四象限顺序和来源类型。@author Andersen
import { computed } from "vue";
import { t, type Row, type Key, quadrants } from "../../bridge";
export type Priority = keyof typeof quadrants.value;
export const order: Priority[] = ["Q1", "Q2", "Q3", "Q4"];
export const hints = computed(() => ({
  Q1: t("立即处理", "Do first"),
  Q2: t("安排时间", "Schedule"),
  Q3: t("考虑委派", "Delegate"),
  Q4: t("稍后再看", "Later"),
}));
export type Task = {
  id?: string;
  title: string;
  person: string;
  due: number | null;
  quadrant: Priority;
  done: boolean;
  suggested: boolean;
  remind: boolean;
  source?: Key & { subject: string };
};
export function createTask(q: Priority = "Q2", mail?: Row): Task {
  return {
    title: Array.from(mail?.title ?? "")
      .slice(0, 160)
      .join(""),
    quadrant: q,
    person: "",
    remind: true,
    due: null,
    done: false,
    suggested: false,
    source: mail
      ? { owner: mail.owner, id: mail.id, subject: mail.title }
      : undefined,
  };
}
export { avatarColor, providerIcon } from "../../shared/icons/mail";
