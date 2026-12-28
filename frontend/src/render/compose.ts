// 只在受限富文本和编辑器 JSON 之间转换，不解析 HTML 或读取外部地址。@author Andersen
import type { JSONContent } from "@tiptap/vue-3";
import type { Block, Paragraph } from "../bridge";
export const marks = ["bold", "italic", "underline", "strike"] as const;
// 新建、重开、模板和签名共享同一恢复路径。
export function paragraphs(
  rows: Block[][],
  meta: Paragraph[] = [],
): JSONContent[] {
  const result: JSONContent[] = [];
  rows.forEach((row, i) => {
    const { list, align } = meta?.[i] ?? {};
    const level =
      row.length && row.every((v) => v.bold && v.size === row[0].size)
        ? [0, 28, 24, 21].indexOf(row[0].size ?? 0)
        : 0;
    const paragraph: JSONContent = {
      type: level > 0 && !list ? "heading" : "paragraph",
      attrs: { level, align: align || "left" },
      content: [],
    };
    for (const v of row) {
      if (v.picture != null) {
        paragraph.content!.push({
          type: "picture",
          attrs: { picture: v.picture, width: v.width },
        });
        continue;
      }
      if (v.table) {
        paragraph.content!.push({ type: "grid", attrs: { table: v.table } });
        continue;
      }
      if (!v.text) continue;
      const formats: NonNullable<JSONContent["marks"]> = marks
        .filter((k) => v[k] && !(paragraph.type === "heading" && k === "bold"))
        .map((type) => ({ type }));
      const size =
        paragraph.type === "heading" || v.size === 15 ? undefined : v.size;
      if (v.family || size || (v.color != null && v.color !== 0x202124))
        formats.push({
          type: "ink",
          attrs: { family: v.family, size, color: v.color },
        });
      if (v.link) formats.push({ type: "webLink", attrs: { link: v.link } });
      paragraph.content!.push({ type: "text", text: v.text, marks: formats });
    }
    if (list) {
      if (result.at(-1)?.type !== list)
        result.push({ type: list, content: [] });
      result.at(-1)!.content!.push({ type: "listItem", content: [paragraph] });
    } else result.push(paragraph);
  });
  return result.length ? result : [{ type: "paragraph" }];
}
// 空段落也单独保留元数据。无法无损表达的嵌套列表不覆盖已保存内容。
export function encode(content: JSONContent[]) {
  const blocks: Block[][] = [],
    meta: Paragraph[] = [];
  function append(p: JSONContent, list?: string) {
    if (!["paragraph", "heading"].includes(p.type ?? ""))
      throw new Error("请先取消嵌套列表");
    const size = p.type === "heading" ? [0, 28, 24, 21][p.attrs!.level] : 0;
    meta.push({ list, align: p.attrs?.align });
    blocks.push(
      (p.content ?? []).map((v) => {
        if (v.type === "picture" || v.type === "grid")
          return { text: "", ...v.attrs };
        const b: Block = { text: v.text ?? "" };
        for (const mark of v.marks ?? []) {
          if (mark.type === "ink" || mark.type === "webLink")
            Object.assign(b, mark.attrs);
          else if (marks.includes(mark.type as (typeof marks)[number]))
            Object.assign(b, { [mark.type!]: true });
        }
        if (size) {
          b.size = size;
          b.bold = true;
        }
        return b;
      }),
    );
  }
  for (const n of content) {
    if (n.type === "bulletList" || n.type === "orderedList") {
      for (const item of n.content ?? [])
        for (const p of item.content ?? []) append(p, n.type);
    } else append(n);
  }
  return { blocks, meta };
}
