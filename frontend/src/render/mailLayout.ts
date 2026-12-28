// 只调整分离文档中的排版，不挂载原始 HTML，不读取或请求任何地址。@author Andersen

/// 只把明确的像素尺寸当作固定宽高，百分比和相对单位仍交给浏览器。
function pixels(element: HTMLElement, name: "width" | "height") {
  const value = element.style[name] || element.getAttribute(name) || "";
  return /^\d+(?:\.\d+)?(?:px)?$/i.test(value) ? parseFloat(value) : undefined;
}

/// 没有授权的图标不能让浏览器用完整 alt 撑开状态栏。保留原说明和尺寸，
/// 不猜测图标是成功还是失败。装饰、背景、追踪占位不绘制破图。
export function missingPicture(img: HTMLImageElement) {
  const w = pixels(img, "width");
  const h = pixels(img, "height");
  if (
    img.hasAttribute("data-owl-bg") ||
    (w !== undefined && w <= 1) ||
    (h !== undefined && h <= 1)
  ) {
    img.remove();
    return;
  }
  const alt = img.alt.trim();
  const icon = (w ?? h ?? Infinity) <= 48 && (h ?? w ?? Infinity) <= 48;
  const box = img.ownerDocument.createElement("span");
  if (icon) {
    const width = w ?? h;
    box.style.cssText = `display:inline-block;width:${width}px;height:${h ?? width}px;max-width:100%;vertical-align:middle`;
    if (alt) {
      box.setAttribute("role", "img");
      box.title = alt;
      box.style.background =
        "linear-gradient(135deg,transparent 46%,#9ba4ae 47%,#9ba4ae 53%,transparent 54%) center / 60% 60% no-repeat";
      box.style.boxShadow = "inset 0 0 0 1px #aab3bc";
      box.style.borderRadius = "3px";
    } else box.setAttribute("role", "presentation");
  } else if (alt) {
    box.textContent = alt;
    box.style.cssText =
      "display:inline-block;max-width:100%;white-space:normal;overflow-wrap:anywhere;color:#526172;background:#eff2f5;font:12px/1.5 system-ui;padding:2px 5px;border-radius:3px;box-sizing:border-box";
    if (w) box.style.width = w + "px";
  } else {
    img.remove();
    return;
  }
  img.replaceWith(box);
}

/// 固定表格布局会把单元格的像素宽度当作最低要求。仅对有基准的宽列
/// 换算比例，保留固定图标列、合并单元格与原始的百分比列。
export function fitLayout(root: DocumentFragment) {
  for (const el of root.querySelectorAll<HTMLElement>(
    "table,div,section,article,main,td,th,center",
  )) {
    const min = el.style.minWidth;
    if (/^[\d.]+px$/.test(min) && parseFloat(min) > 96)
      el.style.minWidth = `min(100%, ${min})`;
    if (!(el instanceof HTMLTableElement)) continue;
    const parent = el.parentElement;
    if (
      parent &&
      !el.align &&
      !el.style.marginLeft &&
      !el.style.marginRight &&
      (
        parent.style.textAlign || parent.getAttribute("align")
      )?.toLowerCase() === "center"
    )
      el.style.marginInline = "auto";
    const width = pixels(el, "width");
    if (!width || width < 240) continue;
    // WebKit 在固定布局的表格中会先分配绝对宽度，单靠 max-width 无法收缩。
    if (el.style.tableLayout === "fixed") {
      if (!el.style.maxWidth) el.style.maxWidth = width + "px";
      el.style.width = `min(100%, ${width}px)`;
    }
    for (const row of el.rows) {
      for (const cell of row.cells) {
        const size = pixels(cell, "width");
        if (size && size > 96 && size <= width && cell.colSpan === 1)
          cell.style.width = (size / width) * 100 + "%";
      }
    }
  }
}
