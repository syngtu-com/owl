// 只改写隔离文档中的文字，译文永远不参与标签、属性、样式和图片槽的生成。@author Andersen
import bilingualStyle from "./bilingual.css?inline";
export { bilingualStyle };

/** 宿主核验的原文、译文及链接标签身份。 */
export type TextEdit = [source: string, target: string, link: boolean];
/** 只对当前版本的原信副本应用译文。 */
export type MailTranslation = {
  /** 根据已授权的正文片段生成，不接受 HTML。 */
  edits: TextEdit[];
  /** 同一段落内保留两种文字。 */
  paired: boolean;
  /** 只改变对照顺序，缺省时先展示原文。 */
  translationFirst?: boolean;
  /** 本地化的原文与译文标识，仅对照时展示。 */
  labels?: {
    /** 供辅助功能朗读的原文名称。 */
    original: string;
    /** 供辅助功能朗读的译文名称。 */
    translated: string;
    /** 当前版本的目标语言代码。 */
    lang?: string;
  };
  /** 仅用于本机生成的折叠控件，显示语言跟随宿主。 */
  tailLabels?: { quote: string; subscription: string };
};

/** 图例、文本和隔离文档按相同的 DOM 顺序排列，兼顾选择复制和辅助朗读。 */
export function orderPair<T>(
  original: T,
  translated: T,
  translationFirst = false,
) {
  return translationFirst ? [translated, original] : [original, translated];
}

// 收信解析器按行合并空白。原来相同的普通文字和链接标签不能互相替换。
function key(text: string, link: boolean) {
  return (link ? "a:" : "t:") + text.trim().replace(/\s+/gu, " ");
}

/** 仅沿最后的单列分支检查原信末尾。排除正文、图片和多栏内容，展开不需执行脚本。 */
function foldTail(
  root: DocumentFragment,
  labels: NonNullable<MailTranslation["tailLabels"]>,
) {
  let parent: DocumentFragment | Element = root;
  let hasBody = false;
  while (parent.lastElementChild) {
    const last: Element = parent.lastElementChild;
    const siblings = Array.from(parent.childNodes);
    const index = siblings.indexOf(last);
    if (siblings.slice(index + 1).some((n) => n.textContent?.trim())) return;
    hasBody ||= siblings
      .slice(0, index)
      .some(
        (n) =>
          n.nodeName !== "STYLE" && (n.textContent?.trim().length ?? 0) >= 4,
      );
    if (
      hasBody &&
      last.matches("blockquote,p,div,footer,section") &&
      !last.querySelector("table,img,hr")
    ) {
      const text = last.textContent?.trim() ?? "";
      const quote = last.matches("blockquote");
      const footer =
        text.length <= 720 &&
        /^(?:unsubscribe\b|manage (?:your )?subscriptions?\b|取消订阅|取消邮件订阅|退订|管理订阅)|(?:copyright|©).*(?:unsubscribe|退订)/isu.test(
          text,
        );
      if (text && (quote || footer)) {
        const details = root.ownerDocument.createElement("details");
        const summary = root.ownerDocument.createElement("summary");
        summary.textContent = quote ? labels.quote : labels.subscription;
        summary.style.cssText =
          "cursor:pointer;padding-block:6px;font:13px/1.5 system-ui";
        last.before(details);
        details.append(summary, last);
        return;
      }
    }
    if (
      !last.matches("div,center,section,article,main,table,tbody,tr,td") ||
      (last.matches("td,tr,tbody") && last.previousElementSibling)
    )
      return;
    parent = last;
  }
}

/** 只在可核对的文字节点原位替换。双语只复制相邻行内文字和格式，表格和图片均保留一份。 */
export function translateMail(
  root: DocumentFragment,
  translation: MailTranslation,
) {
  const lookup = new Map<string, string | null>();
  for (const [source, target, link] of translation.edits) {
    const before = source.split("\n");
    const after = target.split("\n");
    if (before.length !== after.length) continue;
    before.forEach((line, i) => {
      const id = key(line, link);
      const value = after[i].trim();
      if (!line.trim() || !value || line.trim() === value) return;
      // 不同上下文给出了冲突的译法时原处保留原文。
      lookup.set(id, lookup.has(id) && lookup.get(id) !== value ? null : value);
    });
  }
  if (!lookup.size) return false;
  if (translation.tailLabels) foldTail(root, translation.tailLabels);
  let changed = false;
  let remaining = 512 * 1024;
  const doc = root.ownerDocument;
  // 只接受不含图片、换行或块级元素的格式节点，避免复制表格、CSS 和授权像素。
  const inline =
    "a,b,big,code,del,em,font,i,ins,kbd,label,mark,s,samp,small,span,strike,strong,sub,sup,time,u,wbr";
  const simple = new WeakSet<Node>();
  for (const el of Array.from(root.querySelectorAll(inline)).reverse()) {
    if (Array.from(el.children).every((child) => simple.has(child)))
      simple.add(el);
  }

  // 使用原子文本边界对齐，不按全文顺序猜测漏译段。任何新文字都只写入 Text。
  function paragraph(nodes: ChildNode[], linked: boolean) {
    if (!nodes.length) return;
    const copy = doc.createElement("span");
    for (const node of nodes) copy.append(node.cloneNode(true));
    const walker = doc.createTreeWalker(copy, NodeFilter.SHOW_TEXT);
    let matched = false;
    while (walker.nextNode()) {
      const text = walker.currentNode as Text;
      const value = lookup.get(
        key(text.data, linked || !!text.parentElement?.closest("a")),
      );
      if (!value || value.length > remaining) continue;
      remaining -= value.length;
      const raw = text.data;
      text.data =
        raw.slice(0, raw.length - raw.trimStart().length) +
        value +
        raw.slice(raw.trimEnd().length);
      matched = true;
    }
    if (!matched) return;
    changed = true;
    if (!translation.paired) {
      nodes[0].before(...Array.from(copy.childNodes));
      for (const node of nodes) node.remove();
      return;
    }
    // 避免复制原信的唯一标识；保留字号、行内样式和链接的外观。
    for (const el of copy.querySelectorAll("[id]")) el.removeAttribute("id");
    const pair = doc.createElement("span");
    pair.setAttribute("data-owl-pair", "");
    const original = doc.createElement("span");
    // 仅添加阅读语义，不在原信或可复制的译文中插入标签文字。
    const labels = translation.labels;
    original.setAttribute("role", "group");
    original.title = labels?.original ?? "原文";
    original.setAttribute("aria-label", original.title);
    copy.setAttribute("role", "group");
    copy.setAttribute("data-owl-translation", "");
    copy.title = labels?.translated ?? "译文";
    copy.setAttribute("aria-label", copy.title);
    if (labels?.lang) copy.lang = labels.lang;
    nodes[0].before(pair);
    for (const node of nodes) original.append(node);
    pair.append(...orderPair(original, copy, translation.translationFirst));
  }

  // 只读遍历原始子节点快照；独立按钮在同一个按钮内对照。
  function visit(parent: DocumentFragment | Element) {
    let group: ChildNode[] = [];
    const linked =
      parent.nodeType === Node.ELEMENT_NODE &&
      !!(parent as Element).closest("a");
    function flush() {
      const visible = group.filter((n) => n.textContent?.trim());
      if (visible.length === 1 && visible[0].nodeName === "A")
        visit(visible[0] as Element);
      else paragraph(group, linked);
      group = [];
    }
    for (const node of Array.from(parent.childNodes)) {
      if (node.nodeType === Node.TEXT_NODE || simple.has(node))
        group.push(node);
      else {
        flush();
        if (
          node.nodeType === Node.ELEMENT_NODE &&
          !["STYLE", "SUMMARY"].includes(node.nodeName)
        )
          visit(node as Element);
      }
    }
    flush();
  }
  visit(root);
  return changed;
}
