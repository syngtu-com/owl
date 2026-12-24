//! 窗口输入法使用 UTF-16，文档内部和 GPUI 字形使用 UTF-8。
//! @author Andersen
use super::*;

/// 将系统字符偏移换算为安全的字节边界。
fn byte(text: &str, offset: usize) -> usize {
    let mut utf16 = 0;
    for (i, c) in text.char_indices() {
        if utf16 + c.len_utf16() > offset {
            return i;
        }
        utf16 += c.len_utf16();
    }
    text.len()
}
/// 将系统选区换算为内部字节范围。
fn bytes(text: &str, r: Range<usize>) -> Range<usize> {
    byte(text, r.start)..byte(text, r.end.max(r.start))
}
/// 将字节范围还原为系统字符单元。
fn units(text: &str, r: Range<usize>) -> Range<usize> {
    let a = text[..r.start].encode_utf16().count();
    a..a + text[r].encode_utf16().count()
}
impl Rich {
    /// 输入变更时维护选区和可撤销快照。
    fn input(
        &mut self,
        r: Option<Range<usize>>,
        s: &str,
        mark: bool,
        select: Option<Range<usize>>,
    ) {
        let range = r
            .map(|r| bytes(&self.doc.text, r))
            .or_else(|| self.marked.clone())
            .unwrap_or_else(|| self.doc.selection());
        if self.marked.is_none() {
            self.checkpoint();
        }
        self.follow.set(true);
        let start = range.start;
        let s = s.replace("\r\n", "\n").replace('\r', "\n");
        self.doc.replace(range, &s);
        self.marked = (mark && !s.is_empty()).then_some(start..start + s.len());
        if let Some(r) = select {
            let local = bytes(&s, r);
            self.doc.anchor = start + local.start;
            self.doc.cursor = start + local.end;
        }
    }
    /// 生成当前选择对应的剪贴板内容。
    pub fn copy_item(&self) -> ClipboardItem {
        let r = self.doc.selection();
        if r.len() == OBJECT.len_utf8()
            && let Some(Node::Image { index, .. }) = self.doc.objects.get(&r.start)
            && let Some((_, pic)) = self.pictures.iter().find(|(i, _)| i == index)
        {
            return ClipboardItem::new_image(pic);
        }
        ClipboardItem::new_string(self.doc.selected_text())
    }
    /// 处理键盘移动、编辑及快捷操作。
    pub fn key(&mut self, k: &KeyDownEvent, w: &mut Window, cx: &mut Context<Owl>) {
        if self.marked.is_some() {
            return;
        }
        let key = k.keystroke.key.as_str();
        let mods = k.keystroke.modifiers;
        let command = if cfg!(target_os = "macos") {
            mods.platform
        } else {
            mods.control
        };
        let d = &self.doc;
        let pos = d.cursor;
        let left = || {
            d.text[..pos]
                .char_indices()
                .next_back()
                .map_or(0, |(i, _)| i)
        };
        let right = || pos + d.text[pos..].chars().next().map_or(0, char::len_utf8);
        let home = || d.text[..pos].rfind('\n').map_or(0, |i| i + 1);
        let end = || d.text[pos..].find('\n').map_or(d.text.len(), |i| i + pos);
        let r = d.selection();
        match key {
            "b" | "i" | "u" if command && d.markdown => {
                if key != "u" {
                    let marker = if key == "b" { "**" } else { "*" };
                    self.insert_snippet(marker, "文字", marker, false);
                }
            }
            "b" if command => self.format(|f| f.bold = !f.bold, w, cx),
            "i" if command => self.format(|f| f.italic = !f.italic, w, cx),
            "u" if command => self.format(|f| f.underline = !f.underline, w, cx),
            "left" | "right" | "up" | "down" | "home" | "end" => {
                let next = match key {
                    "home" => {
                        if command {
                            0
                        } else {
                            home()
                        }
                    }
                    "end" => {
                        if command {
                            d.text.len()
                        } else {
                            end()
                        }
                    }
                    "left" if command => home(),
                    "right" if command => end(),
                    "left" if !mods.shift && !r.is_empty() => r.start,
                    "right" if !mods.shift && !r.is_empty() => r.end,
                    "left" => left(),
                    "right" => right(),
                    _ => {
                        let up = key == "up";
                        let edge = if up { 0 } else { d.text.len() };
                        if command {
                            edge
                        } else {
                            self.layout
                                .caret(pos)
                                .and_then(|b| {
                                    self.layout.hit(point(
                                        b.left(),
                                        if up {
                                            b.top() - px(6.)
                                        } else {
                                            b.bottom() + px(6.)
                                        },
                                    ))
                                })
                                .filter(|i| if up { *i < pos } else { *i > pos })
                                .unwrap_or(edge)
                        }
                    }
                };
                self.doc.select(next, mods.shift);
            }
            "enter" | "backspace" | "delete" => {
                let row = d.row(pos);
                if r.is_empty()
                    && d.para(row).list != List::None
                    && pos == home()
                    && (key == "backspace" || key == "enter" && end() == pos)
                {
                    self.checkpoint();
                    self.doc.paras[row].list = List::None;
                } else {
                    let range = if r.is_empty() {
                        match key {
                            "backspace" => (if command { home() } else { left() })..pos,
                            "delete" => pos..right(),
                            _ => r,
                        }
                    } else {
                        r
                    };
                    let reset_title = key == "enter"
                        && !d.markdown
                        && pos == end()
                        && d.typing.bold
                        && matches!(d.typing.size, 28 | 24 | 21);
                    self.checkpoint();
                    if reset_title {
                        self.doc.typing = Font::default();
                    }
                    self.doc
                        .replace(range, if key == "enter" { "\n" } else { "" });
                }
            }
            _ => return,
        }
        self.follow.set(true);
        w.notify_text_input_changed(&self.focus);
        cx.stop_propagation();
        cx.notify();
    }
}
impl EntityInputHandler for Owl {
    /// 返回系统输入服务请求区间内的文字。
    fn text_for_range(
        &mut self,
        r: Range<usize>,
        adjusted: &mut Option<Range<usize>>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<String> {
        let text = &self.editor.as_ref()?.rich.doc.text;
        let r = bytes(text, r);
        *adjusted = Some(units(text, r.clone()));
        Some(text[r].into())
    }
    /// 以十六位编码单元统计文字长度。
    fn text_length_utf16(&mut self, _: &mut Window, _: &mut Context<Self>) -> Option<usize> {
        Some(self.editor.as_ref()?.rich.doc.text.encode_utf16().count())
    }
    /// 向系统报告当前选择及方向。
    fn selected_text_range(
        &mut self,
        _: bool,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        let d = &self.editor.as_ref()?.rich.doc;
        Some(UTF16Selection {
            range: units(&d.text, d.selection()),
            reversed: d.anchor > d.cursor,
        })
    }
    /// 接收系统选区并更新插入点。
    fn set_selected_text_range(&mut self, r: Range<usize>, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(e) = &mut self.editor {
            let d = &mut e.rich.doc;
            let range = bytes(&d.text, r);
            d.anchor = range.start;
            d.cursor = range.end;
            w.notify_text_selection_changed(&e.rich.focus);
            cx.notify();
        }
    }
    /// 查询输入法尚未提交的组合范围。
    fn marked_text_range(&self, _: &mut Window, _: &mut Context<Self>) -> Option<Range<usize>> {
        let r = &self.editor.as_ref()?.rich;
        Some(units(&r.doc.text, r.marked.clone()?))
    }
    /// 结束当前输入法组合状态。
    fn unmark_text(&mut self, w: &mut Window, cx: &mut Context<Self>) {
        if let Some(e) = &mut self.editor {
            e.rich.marked = None;
            w.notify_text_input_changed(&e.rich.focus);
            cx.notify();
        }
    }
    /// 提交替换文字并清理组合标记。
    fn replace_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        s: &str,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(e) = &mut self.editor
            && e.rich.panel.is_none()
            && e.rich.preview.is_none()
            && !self.busy
        {
            e.rich.input(r, s, false, None);
            w.notify_text_input_changed(&e.rich.focus);
            cx.notify();
        }
    }
    /// 更新候选文字及组合区内的选区。
    fn replace_and_mark_text_in_range(
        &mut self,
        r: Option<Range<usize>>,
        s: &str,
        select: Option<Range<usize>>,
        w: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(e) = &mut self.editor
            && e.rich.panel.is_none()
            && e.rich.preview.is_none()
            && !self.busy
        {
            e.rich.input(r, s, true, select);
            w.notify_text_input_changed(&e.rich.focus);
            cx.notify();
        }
    }
    /// 区分剪贴板中的图片和文字。
    fn paste(&mut self, item: ClipboardItem, w: &mut Window, cx: &mut Context<Self>) {
        if self.busy
            || self
                .editor
                .as_ref()
                .is_none_or(|e| e.rich.panel.is_some() || e.rich.preview.is_some())
        {
            return;
        }
        if let Some(image) = item.entries().iter().find_map(|entry| match entry {
            ClipboardEntry::Image(image) => Some(image),
            _ => None,
        }) {
            self.paste_picture(image.bytes().to_vec(), w, cx);
        } else if let Some(paths) = item.entries().iter().find_map(|entry| match entry {
            ClipboardEntry::ExternalPaths(p) => Some(p.paths()),
            _ => None,
        }) {
            self.add_paths(true, Some(paths.to_vec()), w, cx);
        } else if let Some(text) = item.text() {
            self.replace_text_in_range(None, &text, w, cx);
        }
    }
    /// 为系统候选框定位屏幕坐标。
    fn bounds_for_range(
        &mut self,
        r: Range<usize>,
        _: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let rich = &self.editor.as_ref()?.rich;
        rich.layout.caret(byte(&rich.doc.text, r.start))
    }
    /// 将屏幕命中位置转换为字符下标。
    fn character_index_for_point(
        &mut self,
        p: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        let r = &self.editor.as_ref()?.rich;
        let pos = r.layout.hit(p)?;
        Some(r.doc.text.get(..pos)?.encode_utf16().count())
    }
}

#[cfg(test)]
mod tests {
    use super::{byte, bytes, units};
    /// 汉字和补充平面字符不应造成选择错位。
    #[test]
    fn chinese_and_surrogate_pairs_preserve_selection() {
        let s = "一句🦉话";
        assert_eq!(bytes(s, 2..4), 6..10);
        assert_eq!(units(s, 6..10), 2..4);
        assert_eq!(byte(s, 3), 6);
        assert_eq!(byte(s, 100), s.len());
    }
}
