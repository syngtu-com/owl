// AI 回复、分析、报告和 Markdown 预览共用只读渲染入口。@author Andersen
import type { Directive } from "vue";
import DOMPurify from "dompurify";
import { marked } from "marked";
import { inertFragment, maxSourceLength } from "./inert";
import { tags } from "./textTags";

/// 仅插入净化后的排版节点，避免清洗结果再次被当作 HTML 字符串解析。
function render(element: HTMLElement, text: string) {
  try {
    if (DOMPurify.isSupported && text.length <= maxSourceLength) {
      const fragment = DOMPurify.sanitize(
        inertFragment(marked.parse(text, { async: false })),
        {
          RETURN_DOM_FRAGMENT: true,
          ALLOWED_TAGS: tags,
          ALLOWED_ATTR: [],
          ALLOW_DATA_ATTR: false,
          ALLOW_ARIA_ATTR: false,
        },
      );
      if (fragment) {
        element.replaceChildren(fragment);
        return;
      }
    }
  } catch {
    // 解析失败时使用原始纯文本，不能保留上一封邮件的内容。
  }
  element.textContent = text;
}

/// 同一段内容在父组件刷新时保留选区，流式更新只渲染变化的文本。
export const vMarkdown: Directive<HTMLElement, string> = {
  mounted(el, { value }) {
    render(el, value);
  },
  updated(el, { value, oldValue }) {
    if (value !== oldValue) render(el, value);
  },
};
