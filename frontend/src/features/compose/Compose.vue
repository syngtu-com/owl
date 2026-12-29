<script setup lang="ts">
import { confirmEnter, plainKey } from "../../shared/composables/keyboard";
import SegmentGroup from "../../shared/ui/SegmentGroup.vue";
// 受限富文本、Markdown 和旧版草稿共用保存队列。@author Andersen
import {
  defineAsyncComponent,
  shallowRef,
  ref,
  computed,
  watch,
  onBeforeUnmount,
  nextTick,
} from "vue";
import { EditorContent, useEditor } from "@tiptap/vue-3";
import StarterKit from "@tiptap/starter-kit";
import {
  AlignCenter,
  AlignRight,
  AlignLeft,
  Bold,
  Italic,
  Underline,
  Strikethrough,
  Send,
  CheckCheck,
  SquarePen,
  Paperclip,
  X,
  Save,
  Undo2,
  Redo2,
  RemoveFormatting,
  ChevronDown,
  ChevronUp,
  Languages,
  Signature,
  LayoutTemplate,
  Image,
  Eye,
  Monitor,
  Smartphone,
  List,
  ListOrdered,
  Link,
  Table,
  Heading1,
  Heading2,
  Code,
  Quote,
  SquareCheck,
  FileCode,
  Minus,
} from "lucide-vue-next";
import {
  call,
  warn,
  initial,
  type Draft,
  type Picture,
  msg,
} from "../../bridge";
import { primaryKey } from "../../platform/desktopInput";
import MailFrame from "../../render/MailFrame.vue";
import { vMarkdown } from "../../render/index";
import { extensions, encode, paragraphs, marks, colors } from "./writing";
import AttachmentCard from "../mail/AttachmentCard.vue";
import Envelope from "./Envelope.vue";
const StationeryPanel = defineAsyncComponent(
  () => import("./StationeryPanel.vue"),
);
const props = defineProps<{
  draft: Draft & {
    quote?: {
      text: string;
      images: number;
      deferred?: boolean;
      html?: string | null;
      pictures?: Record<string, string>;
    } | null;
  };
  body: string;
}>();
// 独立原信由宿主保管，不能经编辑、签名、翻译或粘贴改写其内容。
const removedQuote = ref(false);
const original = computed(() =>
  removedQuote.value ? null : props.draft.quote,
);
// 偏好只存在当前主窗口中，不能覆盖回复和已保存草稿指定的身份。
const preferred = defineModel<string>("preferred", { required: true });
const emit = defineEmits<{ close: [] }>();
const form = ref({ ...props.draft }),
  busy = ref(false),
  savingSnapshot = ref(false),
  saved = ref(false),
  dirty = ref(false);
const senders = computed(
  () => initial.value?.accounts.filter((a) => a.enabled) ?? [],
);
const owner = ref(
  props.draft.owner ??
    senders.value.find((a) => a.email === form.value.from)?.key,
);
const sender = computed(() => senders.value.find((a) => a.key === owner.value));
const source = ref(form.value.markdown ?? ""),
  md = ref(form.value.markdown != null),
  preview = ref(false),
  phone = ref(false),
  attachSource = ref(!!form.value.attachSource);
// 预览才解码受限排版，退出预览后释放内联图片文档，不随每次输入重绘。
const quoteDocument = shallowRef<{
  html?: string | null;
  pictures?: Record<string, string>;
}>();
// 仅在用户进入预览后请求当前草稿的引文排版。退出时丢弃解码用数据。
watch([preview, original], async ([show, quoted], _, cleanup) => {
  quoteDocument.value = undefined;
  if (!show || !quoted?.deferred) return;
  let active = true;
  cleanup(() => {
    active = false;
  });
  try {
    const result = await call<NonNullable<typeof quoteDocument.value>>(
      "quotePreview",
      { id: props.draft.id },
    );
    if (active) quoteDocument.value = result;
  } catch (error) {
    if (active) warn(error);
  }
});
const quotePreview = computed(() =>
  preview.value
    ? (quoteDocument.value?.html ?? original.value?.html)
    : undefined,
);
const pictures = [...(props.draft.pictures ?? [])];
const library = ref<{ name: string; id: number }[]>(),
  signature = ref(false),
  name = ref(""),
  more = ref(false);
const panel = ref(""),
  url = ref(""),
  caption = ref(""),
  grid = ref<string[][]>([]),
  sourceBox = ref<HTMLTextAreaElement>();
const translation = ref<{
  original: string;
  from: number;
  to: number;
  answer: string;
  version: number;
}>();
const content = paragraphs(
  form.value.blocks ?? form.value.body.split("\n").map((text) => [{ text }]),
  form.value.meta,
);
if (props.body)
  content.unshift(
    ...paragraphs((props.body + "\n").split("\n").map((text) => [{ text }])),
  );
const editor = useEditor({
  extensions: [
    StarterKit.configure({
      heading: { levels: [1, 2, 3] },
      blockquote: false,
      horizontalRule: false,
      codeBlock: false,
      code: false,
      link: false,
      hardBreak: false,
      dropcursor: false,
      gapcursor: false,
      trailingNode: false,
    }),
    ...extensions(pictures),
  ],
  content: { type: "doc", content },
  onUpdate: changed,
  // 回复和重开草稿优先定位正文，不改变已有选区或触发编辑。
  onCreate: ({ editor }) => {
    if (!form.value.to || preview.value || locked.value) return;
    if (md.value) sourceBox.value?.focus({ preventScroll: true });
    else editor.commands.focus("start", { scrollIntoView: false });
  },
  editorProps: {
    // 键盘向上移动时给吸顶的格式栏预留一行空间，避免遮住光标。
    scrollThreshold: { top: 46, left: 0, right: 0, bottom: 0 },
    scrollMargin: { top: 54, left: 0, right: 0, bottom: 8 },
    attributes: {
      role: "textbox",
      "aria-label": msg("ui.compose.messageBody"),
      "aria-multiline": "true",
    },
    handlePaste: (_, e) => {
      const f = e.clipboardData?.files[0];
      if (!f?.type.startsWith("image/")) return false;
      picture(f).catch(warn);
      return true;
    },
    handleClick: (_, pos, e) => {
      if (preview.value || locked.value) return false;
      const target = e.target as HTMLElement;
      if (target.closest("table")) {
        nextTick(() => editTable());
        return false;
      }
      if (target.closest(".draft-link")) {
        nextTick(() => editLink());
        return false;
      }
      return false;
    },
  },
});
// 在草稿操作期间保持可输入，最后一次提交单独冻结界面。
const locked = ref(false);
// 自动保存只提交当时的快照，后续模式切换由 version 追踪。插图、模板、
// 附件和最终提交仍需独占草稿，避免回包写入已切换的编辑器。
const modeBusy = computed(() => busy.value && !savingSnapshot.value);
const ink = computed(() => editor.value?.getAttributes("ink") ?? {});
const level = computed(() => editor.value?.getAttributes("heading").level ?? 0);
function hidePanel() {
  library.value = undefined;
  panel.value = "";
  translation.value = undefined;
}
function toggleMarkdown() {
  const e = editor.value;
  if (!e || modeBusy.value) return;
  if (md.value)
    e.commands.setContent({
      type: "doc",
      content: paragraphs(source.value.split("\n").map((text) => [{ text }])),
    });
  else {
    const { blocks, meta } = payload();
    if (
      blocks.some((row) =>
        row.some(
          (v) =>
            v.table ||
            v.picture != null ||
            v.size ||
            v.family ||
            v.color != null ||
            v.link ||
            marks.some((k) => v[k]),
        ),
      ) ||
      meta.some((v) => v.list || (v.align && v.align !== "left"))
    ) {
      warn(msg("ui.compose.startASeparateMarkdownDraftToPreserve"));
      return;
    }
    source.value = e.getText({ blockSeparator: "\n" });
  }
  md.value = !md.value;
  preview.value = false;
  void nextTick(focusBody);
  hidePanel();
  changed();
}
function payload(selected = false) {
  const e = editor.value!;
  if (selected && !e.state.selection.empty) {
    const slice = e.state.selection.content();
    return encode(slice.content.toJSON() ?? []);
  }
  return encode(e.getJSON().content ?? []);
}
// 只把正文引用的图片索引交给宿主核算容量，撤销栈里的图片无需计入本次附件额度。
function usedImages() {
  const indices: number[] = [];
  if (!md.value)
    editor.value?.state.doc.descendants((node) => {
      if (node.type.name === "picture") indices.push(node.attrs.picture);
    });
  return indices;
}
function insert(v: Partial<Draft>) {
  const e = editor.value!;
  if (v.pictures) pictures.push(...v.pictures);
  const nodes = paragraphs(
    v.blocks ?? (v.body ?? "").split("\n").map((text) => [{ text }]),
    v.meta,
  );
  const chain = e.chain().focus();
  if (signature.value) chain.insertContentAt(e.state.doc.content.size, nodes);
  else chain.insertContent(nodes);
  if (!chain.run()) throw new Error(msg("ui.compose.cannotInsert"));
  if (!signature.value && !form.value.subject.trim())
    form.value.subject = v.subject ?? "";
  hidePanel();
}
async function stationery(action: string, entry?: number) {
  if (busy.value || !editor.value) return;
  busy.value = true;
  try {
    const input = {
      id: form.value.id,
      action,
      entry,
      signature: signature.value,
      sender: owner.value,
      usedImages: usedImages(),
    };
    if (action === "load") {
      const saved = await call<Partial<Draft>>("stationery", input);
      if (
        owner.value === input.sender &&
        signature.value === input.signature &&
        library.value
      )
        insert(saved);
    } else {
      const entries = await call<NonNullable<typeof library.value>>(
        "stationery",
        action === "save"
          ? {
              ...input,
              name: name.value,
              subject: form.value.subject,
              ...payload(true),
            }
          : input,
      );
      if (input.sender !== owner.value || input.signature !== signature.value)
        return;
      library.value = entries;
      if (action === "save") name.value = "";
    }
  } finally {
    busy.value = false;
  }
}
async function showLibrary(sig: boolean) {
  const close = library.value && signature.value === sig;
  hidePanel();
  if (close) return;
  signature.value = sig;
  name.value = "";
  await stationery("list");
}
async function picture(file?: File) {
  if (busy.value || !editor.value) return;
  if (file && file.size > 4194304)
    throw new Error(msg("ui.compose.imageExceeds4Mib"));
  busy.value = true;
  try {
    let bytes: string | undefined;
    if (file) {
      const data = new Uint8Array(await file.arrayBuffer());
      let raw = "";
      for (let i = 0; i < data.length; i += 16384)
        raw += String.fromCharCode(...data.subarray(i, i + 16384));
      bytes = btoa(raw);
    }
    // 批量插入共用一次编辑事务，撤销时恢复原来的光标和选区。
    type InsertedPicture = { index: number; picture: Picture };
    const result = await call<InsertedPicture[] | InsertedPicture | null>(
      "picture",
      {
        id: form.value.id,
        bytes,
        removeQuote: removedQuote.value,
        usedImages: usedImages(),
      },
    );
    if (result) {
      const batch = Array.isArray(result) ? result : [result];
      for (const item of batch) pictures[item.index] = item.picture;
      editor.value
        .chain()
        .focus()
        .insertContent(
          batch.map((item) => ({
            type: "picture",
            attrs: { picture: item.index },
          })),
        )
        .run();
    }
  } finally {
    busy.value = false;
  }
}
function editTable() {
  hidePanel();
  const old = editor.value?.getAttributes("grid").table as
    string[][] | undefined;
  grid.value = old
    ? old.map((row) => [...row])
    : [
        ["", ""],
        ["", ""],
      ];
  panel.value = "table";
}
function editLink() {
  const e = editor.value!;
  hidePanel();
  e.commands.extendMarkRange("webLink");
  url.value = e.getAttributes("webLink").link ?? "https://";
  const { from, to } = e.state.selection;
  caption.value = e.state.doc.textBetween(from, to);
  panel.value = "link";
}
function applyLink() {
  let link: URL;
  try {
    link = new URL(url.value);
    if (
      !["http:", "https:"].includes(link.protocol) ||
      link.username ||
      link.password ||
      link.href.length > 2048
    )
      throw Error();
  } catch {
    warn(msg("ui.compose.enterAnHttpOrHttpsUrl"));
    return;
  }
  editor.value
    ?.chain()
    .focus()
    .insertContent({
      type: "text",
      text: caption.value || link.href,
      marks: [{ type: "webLink", attrs: { link: link.href } }],
    })
    .run();
  hidePanel();
}
async function translate() {
  const e = editor.value!;
  hidePanel();
  const { doc, selection } = e.state;
  const from = selection.empty ? 0 : selection.from,
    to = selection.empty ? doc.content.size : selection.to;
  const original = doc.textBetween(from, to, "\n", "\ufffc");
  if (
    !original.trim() ||
    original.includes("\ufffc") ||
    Array.from(original).length > 12000
  ) {
    warn(msg("ui.compose.selectUpTo12000CharactersWithout"));
    return;
  }
  if (dirty.value) {
    await saveDraft("auto");
    if (dirty.value) return;
  }
  busy.value = true;
  try {
    const n = version;
    const answer = await call<string>("draftTranslation", {
      id: form.value.id,
      body: original,
    });
    if (n === version)
      translation.value = { from, to, original, answer, version: n };
  } finally {
    busy.value = false;
  }
}
function replaceTranslation() {
  const v = translation.value;
  if (!v || v.version !== version) return;
  editor.value
    ?.chain()
    .focus()
    .insertContentAt(
      { from: v.from, to: v.to },
      paragraphs(v.answer.split("\n").map((text) => [{ text }])),
    )
    .run();
  hidePanel();
}
const mdTools = computed(
  () =>
    [
      [
        Heading1,
        msg("ui.compose.heading1"),
        "# ",
        msg("ui.compose.title"),
        "",
        true,
      ],
      [
        Heading2,
        msg("ui.compose.heading2"),
        "## ",
        msg("ui.compose.subtitle"),
        "",
        true,
      ],
      [
        Bold,
        msg("ui.compose.bold2"),
        "**",
        msg("ui.compose.boldText"),
        "**",
        false,
      ],
      [
        Italic,
        msg("ui.compose.italic2"),
        "*",
        msg("ui.compose.italicText"),
        "*",
        false,
      ],
      [
        Strikethrough,
        msg("ui.compose.strike2"),
        "~~",
        msg("ui.compose.text"),
        "~~",
        false,
      ],
      [
        Quote,
        msg("ui.compose.quote"),
        "> ",
        msg("ui.compose.quote2"),
        "",
        true,
      ],
      [
        List,
        msg("ui.compose.bulletList"),
        "- ",
        msg("ui.compose.item"),
        "",
        true,
      ],
      [
        ListOrdered,
        msg("ui.compose.numberedList"),
        "1. ",
        msg("ui.compose.item"),
        "",
        true,
      ],
      [
        SquareCheck,
        msg("ui.compose.checklist"),
        "- [ ] ",
        msg("ui.common.task"),
        "",
        true,
      ],
      [
        Link,
        msg("ui.compose.insertLink"),
        "[",
        msg("ui.compose.linkText"),
        "](https://example.com)",
        false,
      ],
      [
        Table,
        msg("ui.compose.insertTable"),
        "| ",
        msg("ui.compose.item2"),
        msg("ui.compose.statusContentPending"),
        true,
      ],
      [
        Code,
        msg("ui.compose.code"),
        "\x60",
        msg("ui.compose.code2"),
        "\x60",
        false,
      ],
      [
        FileCode,
        msg("ui.compose.codeBlock"),
        "\x60\x60\x60\n",
        msg("ui.compose.code2"),
        "\n\x60\x60\x60",
        true,
      ],
      [Minus, msg("ui.compose.divider"), "\n---\n", "", "", true],
    ] as const,
);
// 原生版把标记放在选区两侧。块级命令只在缺少换行时补行，多行列表逐项编号。
function mdInsert(start: string, sample: string, end: string, block: boolean) {
  const e = sourceBox.value;
  if (!e || preview.value || locked.value || composing.value) return;
  const a = e.selectionStart,
    b = e.selectionEnd;
  const prefix = block && a > 0 && e.value[a - 1] !== "\n" ? "\n" : "";
  const suffix = block && b < e.value.length && e.value[b] !== "\n" ? "\n" : "";
  const text = e.value.slice(a, b) || sample;
  const multi =
    text.includes("\n") && ["- ", "1. ", "> ", "- [ ] "].includes(start);
  let number = 0;
  const inner = multi
    ? text
        .split("\n")
        .map((line, index, rows) => {
          if (!line && index === rows.length - 1) return "";
          return (start === "1. " ? ++number + ". " : start) + line;
        })
        .join("\n")
    : start + text + end;
  const replacement = prefix + inner + suffix;
  e.focus({ preventScroll: true });
  // WebKit 与 WebView2 可将插入作为一次原生撤销操作。拒绝命令时保留选区替换路径。
  if (!document.execCommand?.("insertText", false, replacement)) {
    e.setRangeText(replacement, a, b, "end");
    e.dispatchEvent(new Event("input", { bubbles: true }));
  }
  const cursor = multi
    ? a + replacement.length
    : a + prefix.length + start.length;
  e.setSelectionRange(cursor, cursor + (multi ? 0 : text.length));
}
function markdownKey(e: KeyboardEvent) {
  if (e.defaultPrevented || !primaryKey(e)) return;
  const key = e.key.toLowerCase();
  if (!["b", "i", "u"].includes(key)) return;
  e.preventDefault();
  e.stopPropagation();
  if (key === "u" || e.repeat) return;
  const marker = key === "b" ? "**" : "*";
  mdInsert(marker, msg("ui.compose.text"), marker, false);
}
function addressChanged() {
  hidePanel();
  form.value.from = sender.value?.email ?? "";
  // 空白新邮件仅切换发件人不产生空草稿。下一次输入、附加文件或手动保存使用新身份。
  if (
    !dirty.value &&
    !saved.value &&
    !form.value.recovered &&
    !form.value.to &&
    !form.value.cc &&
    !form.value.subject &&
    !form.value.files.length &&
    (md.value ? !source.value : editor.value?.isEmpty)
  )
    return;
  changed();
}
watch(
  () => [form.value.to, form.value.cc, form.value.subject, attachSource.value],
  changed,
);
watch(owner, addressChanged);

let timer = 0,
  version = 0;
function changed() {
  translation.value = undefined;
  dirty.value = true;
  saved.value = false;
  version++;
  clearTimeout(timer);
  timer = window.setTimeout(() => saveDraft("auto"), 1100);
}

if (props.body || props.draft.recovered) changed();
onBeforeUnmount(() => clearTimeout(timer));
async function saveDraft(mode: string, index?: number) {
  if (busy.value) {
    if (mode === "auto") changed();
    return;
  }
  savingSnapshot.value = mode === "auto";
  busy.value = true;
  clearTimeout(timer);
  const current = version,
    id = form.value.id;
  try {
    if (mode === "attach" || mode === "detach") {
      form.value.files = await call<Draft["files"]>(mode, {
        id,
        index,
        removeQuote: removedQuote.value,
        usedImages: usedImages(),
      });
      changed();
      return;
    }
    if (mode === "close" && !dirty.value) {
      // 等待宿主关闭期间禁止重新输入，否则新内容来不及进入保存队列。
      locked.value = true;
      await call("cancelDraft", { id });
      emit("close");
      return;
    }
    const { to, cc, subject } = form.value;
    const final = mode !== "auto";
    locked.value = final;
    if (final) editor.value?.setEditable(false, false);
    await call(mode === "send" ? "send" : "save", {
      id,
      to,
      cc,
      subject,
      markdown: md.value ? source.value : null,
      sender: owner.value,
      attachSource: attachSource.value,
      removeQuote: removedQuote.value,
      ...(md.value ? { blocks: [] } : payload()),
      finish: final,
    });
    if (version === current) {
      saved.value = true;
      dirty.value = false;
    }
    if (final) emit("close");
  } catch (e) {
    warn(e);
    if (mode !== "auto" && dirty.value) changed();
    editor.value?.setEditable(!preview.value, false);
  } finally {
    locked.value = false;
    busy.value = false;
    savingSnapshot.value = false;
  }
}
// 选择菜单、对齐及快捷键统一在编辑器作用域处理。
const select = (e: Event) => (e.target as HTMLSelectElement).value;
const composing = ref(false),
  scrollBox = ref<HTMLElement>();
// 长信中从吸顶栏打开签名、颜色等面板时，让面板紧贴工具栏显示。取消后回到原编辑位置。
let panelPosition: number | undefined;
watch(
  () => Boolean(panel.value || library.value || translation.value),
  (visible) => {
    const box = scrollBox.value;
    if (!box) return;
    if (visible) {
      const toolbar = box.querySelector<HTMLElement>(".format");
      if (!toolbar || !box.scrollTop) return;
      const offset = toolbar.nextElementSibling?.getBoundingClientRect().top;
      if (
        offset === undefined ||
        offset >= toolbar.getBoundingClientRect().bottom
      )
        return;
      panelPosition = box.scrollTop;
      box.scrollTop += offset - toolbar.getBoundingClientRect().bottom;
    } else if (panelPosition !== undefined) {
      if (!preview.value) box.scrollTop = panelPosition;
      panelPosition = undefined;
    }
  },
  { flush: "post" },
);
let beforePreview = 0;
let sourcePosition:
  | {
      start: number;
      end: number;
      top: number;
      direction: "forward" | "backward" | "none";
    }
  | undefined;
watch(preview, (active) => {
  editor.value?.setEditable(!active, false);
  if (active) {
    beforePreview = scrollBox.value?.scrollTop ?? 0;
    // WebKit 隐藏文本框后可能丢失选区方向。保存位置而非正文，避免复制长稿。
    const box = sourceBox.value;
    sourcePosition = box
      ? {
          start: box.selectionStart,
          end: box.selectionEnd,
          direction: box.selectionDirection,
          top: box.scrollTop,
        }
      : undefined;
  }
  void nextTick(() => {
    if (scrollBox.value) scrollBox.value.scrollTop = active ? 0 : beforePreview;
    if (!active) {
      focusBody();
      const box = sourceBox.value;
      if (box && sourcePosition) {
        box.setSelectionRange(
          sourcePosition.start,
          sourcePosition.end,
          sourcePosition.direction,
        );
        box.scrollTop = sourcePosition.top;
      }
      sourcePosition = undefined;
    }
  });
});
function editMode(markdownMode: boolean) {
  if (markdownMode !== md.value) toggleMarkdown();
  else if (preview.value) preview.value = false;
  else focusBody();
}
function dismissPanel() {
  hidePanel();
  void nextTick(focusBody);
}
function heading(e: Event) {
  const chain = editor.value!.chain().focus().unsetMark("ink").unsetBold();
  const level = Number(select(e)) as 1 | 2 | 3;
  if (level) chain.setHeading({ level }).run();
  else chain.setParagraph().run();
}
function focusBody() {
  if (preview.value || locked.value) return;
  if (md.value) sourceBox.value?.focus({ preventScroll: true });
  else editor.value?.commands.focus(undefined, { scrollIntoView: false });
}
// 在弹出编辑面板内支持键盘连续输入，离开时恢复正文选区。
const linkField = ref<HTMLInputElement>(),
  tablePanel = ref<HTMLElement>();
watch(
  panel,
  (value) => {
    if (value === "link") linkField.value?.focus();
    if (value === "table")
      tablePanel.value?.querySelector<HTMLInputElement>("input")?.focus();
  },
  { flush: "post" },
);
// 菜单和键盘共用当前草稿队列；输入法组字时不提交尚未确认的候选文字。
function save() {
  if (!composing.value && !locked.value && !busy.value)
    return saveDraft("auto");
}
defineExpose({ save });
function key(e: KeyboardEvent) {
  if (
    e.isComposing ||
    composing.value ||
    e.defaultPrevented ||
    e.keyCode === 229
  )
    return;
  if (e.key === "Escape" && plainKey(e)) {
    e.stopPropagation();
    e.preventDefault();
    if (e.repeat) return;
    if (panel.value || library.value || translation.value) {
      hidePanel();
      void nextTick(focusBody);
    } else if (preview.value) {
      preview.value = false;
      void nextTick(focusBody);
    } else saveDraft("close");
  }
  if (primaryKey(e) && e.key.toLowerCase() === "s") {
    e.preventDefault();
    e.stopPropagation();
    if (!e.repeat) void save();
  }
}
</script>
<template>
  <section
    role="dialog"
    aria-modal="true"
    :aria-label="msg('ui.common.compose')"
    class="composer"
    @keydown="key"
    @compositionstart="composing = true"
    @compositionend="composing = false"
  >
    <header class="bar tools">
      <b class="bar compose-title"
        ><SquarePen />{{ msg("ui.common.compose") }}</b
      >
      <SegmentGroup
        class="bar modes"
        :aria-label="msg('ui.compose.editorMode')"
      >
        <button
          :disabled="modeBusy || composing"
          :aria-pressed="!md && !preview"
          :class="{ active: !md && !preview }"
          @click="editMode(false)"
        >
          {{ msg("ui.compose.richText") }}
        </button>
        <button
          :disabled="modeBusy || composing"
          :aria-pressed="md && !preview"
          :class="{ active: md && !preview }"
          @click="editMode(true)"
        >
          Markdown
        </button>
      </SegmentGroup>
      <button
        :disabled="modeBusy || composing"
        :class="{ active: preview }"
        :aria-pressed="preview"
        @click="
          preview = !preview;
          hidePanel();
        "
      >
        <SquarePen v-if="preview" /><Eye v-else />{{
          preview ? msg("ui.compose.backToEditing") : msg("ui.compose.preview")
        }}
      </button>
      <div class="grow" />
      <small
        role="status"
        v-if="saved"
        :title="msg('ui.compose.saved')"
        :aria-label="msg('ui.compose.saved')"
        ><CheckCheck aria-hidden="true" />
        <span>{{ msg("ui.compose.saved") }}</span></small
      >
      <button
        :disabled="busy"
        @click="saveDraft('attach')"
        :title="msg('ui.compose.attach')"
      >
        <Paperclip /><span>{{ msg("ui.compose.attach") }}</span>
      </button>
      <button
        :disabled="busy || !!panel || !!library"
        @click="saveDraft('save')"
        :title="msg('ui.compose.saveDraft')"
      >
        <Save /><span>{{ msg("ui.compose.saveDraft") }}</span>
      </button>
      <button
        class="primary"
        :disabled="busy || !form.to.trim() || !sender || !!panel || !!library"
        @click="saveDraft('send')"
      >
        <Send />{{
          sender?.simulated
            ? msg("ui.compose.simulate")
            : msg("ui.compose.send")
        }}
      </button>
      <button
        :disabled="busy"
        @click="saveDraft('close')"
        :title="msg('ui.compose.saveAndClose')"
      >
        <X />
      </button>
    </header>
    <div ref="scrollBox" class="compose-scroll scroll" :inert="locked">
      <div class="compose-column">
        <small v-if="form.recovered" class="banner">{{
          msg("ui.compose.draftRecoveredCheckYourRecentEdits")
        }}</small>
        <small v-if="form.copy" class="banner">{{
          msg("ui.compose.editingACopyOriginalPreserved")
        }}</small>
        <Envelope
          v-model:owner="owner"
          v-model:preferred="preferred"
          v-model:to="form.to"
          v-model:cc="form.cc"
          v-model:subject="form.subject"
          :sender="sender"
          :senders="senders"
          :busy="busy"
          :disabled="locked || preview"
        />
        <div
          v-if="form.files.length"
          class="bar wrap draft-files"
          role="group"
          :aria-label="msg('ui.common.attachments')"
        >
          <AttachmentCard
            v-for="(file, i) in form.files"
            :key="i"
            :name="file.name"
            :bytes="file.len"
            removable
            :disabled="busy || preview"
            @click="saveDraft('detach', i)"
          />
        </div>
        <SegmentGroup
          v-if="preview"
          class="bar format"
          :aria-label="msg('ui.compose.previewDevice')"
        >
          <Eye />{{ msg("ui.compose.preview2") }}
          <div class="grow" />
          <button
            :aria-pressed="!phone"
            :class="{ active: !phone }"
            @click="phone = false"
          >
            <Monitor />{{ msg("ui.compose.desktop") }}</button
          ><button
            :aria-pressed="phone"
            :class="{ active: phone }"
            @click="phone = true"
          >
            <Smartphone />{{ msg("ui.compose.phone") }}
          </button>
        </SegmentGroup>
        <div v-else-if="md" class="bar format wrap">
          <button
            v-for="[icon, label, a, sample, b, block] in mdTools"
            :key="label"
            :disabled="composing"
            @mousedown.prevent
            @click="mdInsert(a, sample, b, block)"
            :aria-label="label"
            :title="label"
          >
            <component :is="icon" />
          </button>
          <div class="grow" />
          <label
            ><input type="checkbox" v-model="attachSource" />{{
              msg("ui.compose.attachMd")
            }}</label
          >
        </div>
        <div
          v-else-if="editor"
          class="bar format wrap"
          role="group"
          :aria-label="msg('ui.compose.formatting')"
          @mousedown="
            (e) => {
              if ((e.target as Element).closest('button')) e.preventDefault();
            }
          "
        >
          <select
            :aria-label="msg('ui.compose.block')"
            :value="level"
            @change="heading"
          >
            <option :value="0">{{ msg("ui.compose.body") }}</option>
            <option v-for="i in 3" :value="i">
              {{ msg("ui.compose.h") }} {{ i }}
            </option>
          </select>
          <select
            :aria-label="msg('ui.compose.font')"
            :value="ink.family ?? ''"
            @change="
              editor
                .chain()
                .focus()
                .setMark('ink', { family: select($event) || null })
                .run()
            "
          >
            <option value="">{{ msg("ui.compose.default") }}</option>
            <option
              v-for="(n, k) in {
                CjkSans: msg('ui.compose.sansCjk'),
                CjkSerif: msg('ui.compose.serifCjk'),
                Sans: 'Arial',
                Georgia: 'Georgia',
                Serif: 'Times New Roman',
                Mono: msg('ui.compose.mono'),
                Tahoma: 'Tahoma',
                Verdana: 'Verdana',
              }"
              :value="k"
            >
              {{ n }}
            </option>
          </select>
          <select
            :aria-label="msg('ui.compose.size')"
            :value="ink.size ?? [15, 28, 24, 21][level]"
            @change="
              editor
                .chain()
                .focus()
                .setParagraph()
                .setMark('ink', { size: +select($event) })
                .run()
            "
          >
            <option
              v-for="n in [12, 14, 15, 16, 18, 20, 21, 24, 28, 32]"
              :value="n"
            >
              {{ n }} px
            </option>
          </select>
          <i />
          <button
            v-for="(m, i) in marks"
            :aria-pressed="editor.isActive(m)"
            :class="{ active: editor.isActive(m) }"
            @click="editor.chain().focus().toggleMark(m).run()"
            :title="msg(`ui.compose.${m}`)"
          >
            <component :is="[Bold, Italic, Underline, Strikethrough][i]" />
          </button>
          <button
            :title="msg('ui.compose.clearFormatting')"
            @click="editor.chain().focus().clearNodes().unsetAllMarks().run()"
          >
            <RemoveFormatting />
          </button>
          <button
            :title="msg('ui.compose.textColor')"
            @click="panel = panel === 'colors' ? '' : 'colors'"
          >
            <span
              class="ink"
              :style="{
                background:
                  ink.color == null
                    ? 'transparent'
                    : '#' + ink.color.toString(16).padStart(6, '0'),
              }"
            /><ChevronDown />
          </button>
          <button :aria-expanded="more" @click="more = !more">
            <ChevronUp v-if="more" /><ChevronDown v-else />{{
              more
                ? msg("ui.compose.hideFormattingTools")
                : msg("ui.compose.moreFormattingTools")
            }}
          </button>
          <template v-if="more">
            <button
              v-for="[align, icon, n] in [
                ['left', AlignLeft, msg('ui.compose.left')],
                ['center', AlignCenter, msg('ui.compose.center')],
                ['right', AlignRight, msg('ui.compose.right')],
              ] as const"
              :title="n"
              :aria-pressed="editor.isActive({ align })"
              :class="{ active: editor.isActive({ align }) }"
              @click="
                editor
                  .chain()
                  .focus()
                  .updateAttributes('paragraph', { align })
                  .updateAttributes('heading', { align })
                  .run()
              "
            >
              <component :is="icon" />
            </button>
            <button
              :title="msg('ui.compose.bulletList')"
              :aria-pressed="editor.isActive('bulletList')"
              :class="{ active: editor.isActive('bulletList') }"
              @click="editor.chain().focus().toggleBulletList().run()"
            >
              <List />
            </button>
            <button
              :title="msg('ui.compose.numberedList')"
              :aria-pressed="editor.isActive('orderedList')"
              :class="{ active: editor.isActive('orderedList') }"
              @click="editor.chain().focus().toggleOrderedList().run()"
            >
              <ListOrdered />
            </button>
            <button
              :title="
                editor.isActive('webLink')
                  ? msg('ui.compose.editLink')
                  : msg('ui.compose.insertLink')
              "
              @click="editLink"
            >
              <Link />
            </button>
            <button
              :title="
                editor.isActive('grid')
                  ? msg('ui.compose.editTable')
                  : msg('ui.compose.insertTable')
              "
              @click="editTable"
            >
              <Table />
            </button>
            <button
              :title="msg('ui.compose.undo')"
              @click="editor.chain().focus().undo().run()"
            >
              <Undo2 />
            </button>
            <button
              :title="msg('ui.compose.redo')"
              @click="editor.chain().focus().redo().run()"
            >
              <Redo2 />
            </button>
          </template>
          <button
            :disabled="busy"
            :title="msg('ui.compose.insertPicture')"
            @click="picture()"
          >
            <Image />
          </button>
          <div class="grow" />
          <button
            :disabled="busy"
            :title="msg('ui.compose.translateSelectionOrBody')"
            @click="translate"
          >
            <Languages />
          </button>
          <button
            :disabled="busy"
            :aria-expanded="!!library && signature"
            @click="showLibrary(true)"
          >
            <Signature />{{ msg("ui.compose.signatures") }}<ChevronDown />
          </button>
          <button
            :disabled="busy"
            :aria-expanded="!!library && !signature"
            @click="showLibrary(false)"
          >
            <LayoutTemplate />{{ msg("ui.compose.templates") }}<ChevronDown />
          </button>
        </div>
        <div
          class="panel bar wrap ink-options"
          v-if="panel === 'colors'"
          role="group"
          :aria-label="msg('ui.compose.textColor')"
        >
          <button
            v-for="color in colors"
            :key="color"
            :aria-pressed="ink.color === parseInt(color.slice(1), 16)"
            :title="color"
            @click="
              editor
                ?.chain()
                .focus()
                .setMark('ink', { color: parseInt(color.slice(1), 16) })
                .run();
              hidePanel();
            "
          >
            <span class="ink" :style="{ background: color }" />
          </button>
        </div>
        <div class="panel bar wrap link-editor" v-if="panel === 'link'">
          <input
            class="grow"
            ref="linkField"
            :aria-label="msg('ui.compose.text2')"
            :placeholder="msg('ui.compose.text2')"
            v-model="caption"
          /><input
            class="grow"
            aria-label="URL"
            v-model.trim="url"
            @keydown.enter="!composing && confirmEnter($event) && applyLink()"
          /><button @click="applyLink">
            {{
              editor?.isActive("webLink")
                ? msg("ui.compose.updateLink")
                : msg("ui.compose.insertLink")
            }}</button
          ><button
            @click="
              editor?.chain().focus().unsetMark('webLink').run();
              hidePanel();
            "
          >
            {{ msg("ui.compose.unlink") }}</button
          ><button :title="msg('ui.compose.closePanel')" @click="dismissPanel">
            <X />
          </button>
        </div>
        <div
          class="panel stack table-editor"
          ref="tablePanel"
          v-if="panel === 'table'"
        >
          <div class="bar" v-for="(row, i) in grid">
            <input
              class="grow"
              v-for="(_, j) in row"
              v-model="row[j]"
              :aria-label="
                msg('ui.compose.cell', { row: i + 1, column: j + 1 })
              "
            />
          </div>
          <div class="bar wrap">
            <button
              @click="grid.push(grid[0].map(() => ''))"
              :disabled="grid.length >= 30"
            >
              {{ msg("ui.compose.addRow") }}</button><button
              @click="grid.forEach((r) => r.push(''))"
              :disabled="grid[0].length >= 10"
            >
              {{ msg("ui.compose.addColumn") }}</button
            ><button :disabled="grid.length < 2" @click="grid.pop()">
              {{ msg("ui.compose.removeLastRow") }}</button
            ><button
              :disabled="grid[0].length < 2"
              @click="grid.forEach((r) => r.pop())"
            >
              {{ msg("ui.compose.removeLastColumn") }}
            </button>
            <div class="grow" />
            <button
              @click="
                editor
                  ?.chain()
                  .focus()
                  .insertContent({
                    type: 'grid',
                    attrs: { table: grid.map((r) => [...r]) },
                  })
                  .run();
                hidePanel();
              "
            >
              {{
                editor?.isActive("grid")
                  ? msg("ui.compose.updateTable")
                  : msg("ui.compose.insertTable")
              }}</button><button
              :title="msg('ui.compose.closePanel')"
              @click="dismissPanel"
            >
              <X />
            </button>
          </div>
        </div>
        <div v-if="editor?.isActive('picture') && !preview" class="bar">
          <label
            >{{ msg("ui.compose.width")
            }}<input
              type="range"
              min="24"
              max="1200"
              :value="editor.getAttributes('picture').width || 600"
              @input="
                editor.commands.updateAttributes('picture', {
                  width: +select($event),
                })
              " /></label
          ><button
            :title="msg('ui.compose.removeImage')"
            @click="editor.commands.deleteSelection()"
          >
            <X />
          </button>
        </div>
        <div v-if="translation" class="panel stack">
          <p>{{ translation.answer }}</p>
          <div class="bar">
            <button @click="replaceTranslation">
              {{ msg("ui.compose.replaceWithTranslation") }}</button><button
              :title="msg('ui.compose.closeTranslationPreview')"
              @click="dismissPanel"
            >
              <X />
            </button>
          </div>
        </div>
        <StationeryPanel
          v-if="library"
          v-model:name="name"
          :library="library"
          :email="sender?.email"
          :signature="signature"
          :busy="busy"
          :selection="!!editor && !editor.state.selection.empty"
          @close="dismissPanel"
          @insert="insert"
          @action="stationery"
        />
        <small v-if="md && attachSource" class="banner">{{
          msg("ui.compose.includesMessageMdWithTheOriginalLinks")
        }}</small>
        <div v-if="original" class="bar original-summary">
          <Quote /><span class="grow"
            >{{ msg("ui.compose.quotedMessage")
            }}<template v-if="original.images">
              ·
              {{
                msg("ui.compose.quotedImages", { count: original.images })
              }}</template
            ></span
          >
          <button
            v-if="!preview"
            :disabled="busy"
            @click="
              removedQuote = true;
              changed();
              focusBody();
            "
          >
            <X />{{ msg("ui.compose.removeQuote") }}
          </button>
        </div>
        <div
          class="paper"
          :data-preview="preview || undefined"
          @click.self="focusBody"
          :class="{ phone: phone && preview }"
        >
          <article
            class="editor"
            v-if="md && preview"
            v-markdown="source"
          ></article>
          <textarea
            v-if="md"
            v-show="!preview"
            @keydown="markdownKey"
            class="editor"
            ref="sourceBox"
            :disabled="locked"
            v-model="source"
            @input="changed"
            aria-label="Markdown"
          ></textarea>
          <EditorContent
            v-show="!md"
            :class="['editor', { 'is-blank': editor?.isEmpty }]"
            :data-placeholder="msg('ui.compose.writeAMessage')"
            :editor="editor"
          />
          <MailFrame
            v-if="original"
            :html="quotePreview"
            :pictures="quoteDocument?.pictures ?? original?.pictures"
            quote
            :title="msg('ui.compose.quotedMessagePreview')"
          >
            <blockquote class="original-quote" dir="auto">
              {{ original.text }}
            </blockquote>
          </MailFrame>
        </div>
      </div>
    </div>
  </section>
</template>
