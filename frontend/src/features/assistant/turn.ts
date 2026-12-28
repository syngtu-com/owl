// 对话只携带渲染字段和待确认建议，不能直接执行模型输出。@author Andersen
export type Proposal = {
  title: string;
  person: string;
  due: number | null;
  quadrant: string;
  added?: boolean;
  busy?: boolean;
};
export type Turn = {
  ask: string;
  sourceCount?: number;
  contextEnded?: boolean;
  answer: string;
  error?: string;
  replyable?: boolean;
  keyName?: string;
  model?: string;
  time?: number;
  proposals?: Proposal[];
};
