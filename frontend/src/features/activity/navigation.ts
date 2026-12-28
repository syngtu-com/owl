// 仅在当前窗口中传递一次已选任务，不将执行编号写入偏好。@author Andersen
import type { InjectionKey, Ref } from "vue";
export const selectedRun: InjectionKey<Ref<string>> = Symbol("selectedRun");
