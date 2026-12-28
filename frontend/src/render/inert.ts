// 清洗前只允许在无浏览上下文的模板中解析，禁止把原始节点挂到页面。@author Andersen

/// 按 UTF-16 码元限制单次输入，覆盖 Rust 生成的 768 KiB 邮件布局。
export const maxSourceLength = 1024 * 1024;

/// 不附加窗口、不注册自定义元素。超出二次清洗预算时由调用方展示纯文本。
export function inertFragment(source: string) {
  if (source.length > maxSourceLength) throw new RangeError("排版内容过长");
  const doc = document.implementation.createHTMLDocument("");
  const template = doc.createElement("template");
  template.innerHTML = source;
  const fragment = template.content;
  if (fragment.ownerDocument.defaultView !== null || fragment.isConnected)
    throw new Error("无法隔离排版内容");
  const walker = doc.createTreeWalker(fragment, NodeFilter.SHOW_ELEMENT);
  let count = 0;
  while (walker.nextNode()) {
    if (++count > 16384) throw new RangeError("排版节点过多");
  }
  return fragment;
}
