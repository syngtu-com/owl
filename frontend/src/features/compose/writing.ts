// 写信工具栏与编辑器节点。@author Andersen
import { Mark, Node, Extension } from "@tiptap/vue-3";
import { trackResize } from "../../shared/utils/trackResize";
import type { Picture } from "../../bridge";
export { marks, encode, paragraphs } from "../../render/compose";
export const families = {
  CjkSans: 'SimHei, "PingFang SC", sans-serif',
  CjkSerif: 'SimSun, "Songti SC", serif',
  Sans: "Arial, sans-serif",
  Georgia: "Georgia, serif",
  Serif: '"Times New Roman", serif',
  Mono: "monospace",
  Verdana: "Verdana",
  Tahoma: "Tahoma",
};
export const colors = [
  "#202124",
  "#667085",
  "#c93737",
  "#c25a08",
  "#12805b",
  "#1565c0",
  "#7c3cb8",
];
export const hex = (n: number) => "#" + n.toString(16).padStart(6, "0");
// 扩展不解析粘贴的自定义节点，图片只从当前草稿的临时槽位读取。
export function extensions(pictures: Picture[]) {
  return [
    Extension.create({
      name: "paragraphLayout",
      addGlobalAttributes() {
        return [
          {
            types: ["paragraph", "heading"],
            attributes: {
              align: {
                default: "left",
                renderHTML: (a) => ({ style: "text-align:" + a.align }),
              },
            },
          },
        ];
      },
    }),
    Mark.create({
      name: "ink",
      addAttributes: () => ({
        family: { default: null },
        color: { default: null },
        size: { default: null },
      }),
      renderHTML: ({ mark }) => {
        const { family, color, size } = mark.attrs;
        return [
          "span",
          {
            style: [
              family
                ? "font-family:" + families[family as keyof typeof families]
                : "",
              color != null ? "color:" + hex(color) : "",
              size ? "font-size:" + size + "px" : "",
            ].join(";"),
          },
          0,
        ];
      },
    }),
    Mark.create({
      name: "webLink",
      inclusive: false,
      addAttributes: () => ({ link: { default: null } }),
      renderHTML: ({ mark }) => [
        "span",
        { class: "draft-link", title: mark.attrs.link },
        0,
      ],
    }),
    Node.create({
      name: "picture",
      group: "inline",
      inline: true,
      atom: true,
      addAttributes: () => ({
        picture: { default: null },
        width: { default: null },
      }),
      // 编辑器内的手柄不参与粘贴、序列化或邮件正文。松手后只提交一次宽度变更。
      addNodeView() {
        return ({ node, editor, getPos }) => {
          const dom = document.createElement("span");
          dom.className = "inline-picture";
          dom.contentEditable = "false";
          const img = document.createElement("img");
          const pic = pictures[node.attrs.picture];
          img.src = "data:image/png;base64," + (pic?.data ?? "");
          img.alt = pic?.name ?? "";
          img.draggable = false;
          if (node.attrs.width) img.width = node.attrs.width;
          const grip = document.createElement("span");
          grip.className = "resize-picture";
          dom.append(img, grip);
          let cancelResize: (() => void) | undefined;
          grip.onpointerdown = (e) => {
            if (cancelResize || !editor.isEditable) return;
            const pos = getPos();
            if (pos === undefined) return;
            const start = e.clientX;
            const width = img.getBoundingClientRect().width;
            const original = img.getAttribute("width");
            const move = (event: PointerEvent) => {
              img.width = Math.max(
                24,
                Math.min(1200, Math.round(width + event.clientX - start)),
              );
            };
            function cancel() {
              cancelResize = undefined;
              if (original === null) img.removeAttribute("width");
              else img.setAttribute("width", original);
            }
            cancelResize = trackResize(e, {
              move,
              cancel,
              finish(event) {
                const pos = getPos();
                if (
                  event.clientX === start ||
                  !editor.isEditable ||
                  pos === undefined ||
                  editor.state.doc.nodeAt(pos) !== node
                )
                  return cancel();
                // 使用松开位置，不能依赖最后一次合并后的 pointermove。
                move(event);
                cancelResize = undefined;
                editor
                  .chain()
                  .setNodeSelection(pos)
                  .updateAttributes("picture", { width: img.width })
                  .run();
              },
            });
            if (cancelResize) editor.commands.setNodeSelection(pos);
          };
          return {
            dom,
            destroy: () => cancelResize?.(),
            stopEvent: (e) => e.target === grip,
            ignoreMutation: () => true,
          };
        };
      },
      renderHTML: ({ node }) => {
        const pic = pictures[node.attrs.picture];
        return [
          "img",
          {
            src: "data:image/png;base64," + (pic?.data ?? ""),
            alt: pic?.name ?? "",
            width: node.attrs.width || null,
          },
        ];
      },
    }),
    Node.create({
      name: "grid",
      group: "inline",
      inline: true,
      atom: true,
      addAttributes: () => ({ table: { default: [] } }),
      renderHTML: ({ node }) => {
        const table = document.createElement("table");
        for (const row of node.attrs.table) {
          const tr = table.insertRow();
          for (const cell of row) tr.insertCell().textContent = cell;
        }
        return table;
      },
    }),
  ];
}
