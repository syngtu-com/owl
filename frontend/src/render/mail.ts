// 邮件 HTML 只在空权限 iframe 中渲染。@author Andersen
import {
  bilingualStyle,
  translateMail,
  type MailTranslation,
} from "./mailTranslation";
import DOMPurify from "dompurify";
import { fitLayout, missingPicture } from "./mailLayout";
import { inertFragment } from "./inert";
import { tags } from "./textTags";
/// 即使将来增加其他允许的资源类型，邮件仍不得执行代码或访问宿主。
const policy = [
  "default-src 'none'",
  "script-src 'none'",
  "script-src-attr 'none'",
  "connect-src 'none'",
  "frame-src 'none'",
  "worker-src 'none'",
  "object-src 'none'",
  "base-uri 'none'",
  "form-action 'none'",
  "style-src 'unsafe-inline'",
  "img-src data:",
].join("; ");

/// 只从 Rust 授权槽位装入 PNG，邮件附带的 URL 和脚本属性全部丢弃。
export function documentFor(
  html: string,
  slots: Record<string, string>,
  scale = 100,
  translation?: MailTranslation,
) {
  if (!DOMPurify.isSupported || !html) return "";
  try {
    return buildDocument(html, slots, scale, translation);
  } catch {
    // 缓存损坏或清洗失败时绝不返回原始标记。
    return "";
  }
}

/// 先清洗分离文档，再由本地授权表填充图片，最后才序列化给空权限沙箱。
function buildDocument(
  html: string,
  slots: Record<string, string>,
  scale: number,
  translation?: MailTranslation,
) {
  const content = DOMPurify.sanitize(inertFragment(html), {
    RETURN_DOM_FRAGMENT: true,
    FORCE_BODY: true,
    ALLOWED_TAGS: [
      ...tags,
      "style",
      "wbr",
      "kbd",
      "samp",
      "mark",
      "ins",
      "time",
      "main",
      "nav",
      "strike",
      "big",
      "img",
      "center",
      "font",
      "col",
      "colgroup",
      "a",
      "section",
      "header",
      "footer",
      "article",
      "caption",
      "label",
      "figure",
      "figcaption",
      "del",
      "address",
      "dl",
      "dt",
      "dd",
    ],
    ALLOWED_ATTR: [
      "class",
      "id",
      "style",
      "width",
      "height",
      "align",
      "valign",
      "dir",
      "bgcolor",
      "color",
      "face",
      "size",
      "colspan",
      "rowspan",
      "cellpadding",
      "cellspacing",
      "border",
      "alt",
      "src",
      "data-owl-bg",
      "lang",
      "title",
      "start",
      "type",
      "value",
      "role",
    ],
    // DOMPurify 也会用图片 URL 正则过滤普通布局属性。仅豁免不包含资源地址的
    // 排版字段，避免 width、colspan 等在二次清洗时消失。src 仍只取授权槽位。
    ADD_URI_SAFE_ATTR: [
      "data-owl-bg",
      "width",
      "height",
      "align",
      "valign",
      "bgcolor",
      "color",
      "face",
      "size",
      "colspan",
      "rowspan",
      "cellpadding",
      "cellspacing",
      "border",
      "start",
      "type",
      "value",
    ],
    ALLOW_DATA_ATTR: false,
    ALLOW_ARIA_ATTR: false,
    ALLOWED_URI_REGEXP: /^\d{1,3}\.png$/,
  });
  if (!content || !content.hasChildNodes()) return "";
  // 先匹配文字，避免把占位图的说明误认为正文。无法核对时由调用方保留文本译文。
  if (translation && !translateMail(content, translation)) return "";
  // 相同槽位可能被多次引用，按展开后的 Base64 长度扣减预算。
  let remaining = 32 * 1024 * 1024;
  for (const img of content.querySelectorAll("img")) {
    const key = /^(\d{1,3})\.png$/.exec(img.getAttribute("src") ?? "")?.[1];
    img.removeAttribute("src");
    const png = key && Object.hasOwn(slots, key) ? slots[key] : undefined;
    if (
      typeof png === "string" &&
      png.length <= remaining &&
      /^[a-zA-Z0-9+/]+={0,2}$/.test(png)
    ) {
      remaining -= png.length;
      img.setAttribute("src", "data:image/png;base64," + png);
    } else missingPicture(img);
    img.removeAttribute("data-owl-bg");
  }
  fitLayout(content);
  // 表头中的短单词参与表格最小宽度计算，避免被宽度 100% 的相邻列挤成竖排。
  // 很长的编号和地址仍可逐字折行，不扩大整封邮件。
  for (const cell of content.querySelectorAll<HTMLElement>(
    "th, thead td, tbody > tr:first-child > td",
  )) {
    if (
      !cell.style.overflowWrap &&
      /^[a-zA-Z]{2,16}$/.test(cell.textContent?.trim() ?? "")
    )
      cell.style.overflowWrap = "break-word";
  }
  if (!content.hasChildNodes()) return "";
  const output = content.ownerDocument.createElement("template");
  output.content.append(content);
  const clean = output.innerHTML;
  // 只有本地生成的根节点加入 Tab 顺序，避免 Chromium 跳过没有链接的长信。
  // 焦点边框固定在沙箱视口，不遮挡选择操作，也无需给正文脚本或同源权限。
  const focus =
    "html:focus-visible::after{content:'';position:fixed;inset:0;pointer-events:none;border:2px solid Highlight}";
  return (
    `<!doctype html><html tabindex="0"><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="${policy}"><meta name="referrer" content="no-referrer"><style>${focus}${translation?.paired ? bilingualStyle : ""}html{zoom:` +
    Math.min(180, Math.max(70, Number(scale) || 100)) +
    "%;overscroll-behavior-x:none}body{background:white;color:#20262e;font:14px/1.52 system-ui;margin:16px;overflow-wrap:anywhere}:where(img,table,div,section,article,main,center){max-width:100%;box-sizing:border-box}@media(max-width:480px){body{margin:8px}}img{object-fit:contain;-webkit-user-drag:none}a{color:#0969da}pre{white-space:pre-wrap}</style></head><body>" +
    clean +
    "</body></html>"
  );
}
