// 邮件、任务和编辑器共用的四象限顺序和来源类型。@author Andersen
import { computed } from "vue";
import { type Row, type Key, quadrants, msg } from "../../bridge";
export type Priority = keyof typeof quadrants.value;
export const order: Priority[] = ["Q1", "Q2", "Q3", "Q4"];
export const hints = computed(() => ({
  Q1: msg("ui.tasks.doFirst"),
  Q2: msg("ui.tasks.schedule"),
  Q3: msg("ui.tasks.delegate"),
  Q4: msg("ui.tasks.later"),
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
