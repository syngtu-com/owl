//! Reader-only batching. Each part goes through the same delivery check,
//! budget reservation and usage log as an ordinary model request.
//! @author Andersen
use super::*;
use tokio::sync::watch;

/// 分批翻译可恢复的进度记录。
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Progress {
    /// 绑定输入和模型配置的校验值。
    revision: [u8; 32],
    /// 已验证的连续译文片段。
    values: Vec<String>,
    /// 原文片段总数。
    total: usize,
    /// 当前任务的目标语言。
    pub target: String,
}
impl Progress {
    /// 返回已完成和预期片段数。
    pub fn counts(&self) -> (usize, usize) {
        (self.values.len(), self.total)
    }
    /// 仅展示已完成且占位一致的译文。
    pub fn preview(&self, plan: &TranslationPlan) -> TranslatedLayout {
        if self.total != plan.segments.len() {
            return TranslatedLayout::default();
        }
        let mut meta = plan.info.clone();
        let mut output = vec![];
        for (i, t) in self.values.iter().enumerate() {
            if let Some(n) = plan.slots.get(i)
                && let Some(parts) = structure::expand(t, *n)
            {
                output.extend(parts);
            } else {
                return TranslatedLayout::default();
            }
        }
        meta.blocks.truncate(output.len());
        meta.mapped(&output.join("\n"))
    }
}

/// 可暂停的阅读区翻译任务。
pub struct TranslationJob {
    /// 每批沿用的请求约束。
    base: Request,
    /// 最近一次可恢复状态。
    progress: Progress,
    /// 按正文顺序保存的待译内容。
    segments: Vec<String>,
    /// 每段需保留的占位数量。
    slots: Vec<usize>,
    /// 可以直接复用的本地译文。
    local: Vec<Option<String>>,
    /// 跨批次共用的上下文。
    context: context::Context,
    /// 任务绑定的术语和风格。
    preferences: TranslationPreferences,
    /// 是否按完整内容处理。
    whole: bool,
    /// 长段拆分后用于还原的分块信息。
    chunks: Vec<usize>,
    /// 复用的请求外层结构。
    envelope: Value,
    /// 当前批次的结束位置。
    end: usize,
}
impl TranslationJob {
    /// 验证历史进度后决定恢复或重新开始。
    pub fn begin(r: &Request, saved: Option<Progress>) -> Option<Self> {
        let plan = r.translation.as_ref()?;
        if r.kind != Kind::TranslateMail || plan.segments.is_empty() {
            return None;
        }
        let raw = r.body["messages"][1]["content"]
            .as_str()?
            .strip_prefix("以下仅为邮件数据：")?;
        let envelope: Value = serde_json::from_str(raw).ok()?;
        // A paragraph refresh explicitly asks for a new version. It never
        // uses boilerplate. Translations are indexed by the original slot.
        let reuse = envelope.get("主题").is_some() && !plan.info.blocks.is_empty();
        let target = Language::parse(&plan.info.target)?;
        let mut local = vec![];
        let mut offset = 0;
        let revision = stamp(
            &json!([
                1,
                r.config.usage_id(),
                r.config.provider,
                r.config.endpoint,
                r.body,
                plan.info.blocks,
                plan.info.alignment
            ])
            .to_string(),
        );
        let revision = if plan.preferences.is_default() {
            revision
        } else {
            stamp(&json!([revision, plan.preferences]).to_string())
        };
        let mut segments = vec![];
        let mut slots = vec![];
        let mut chunks = vec![];
        for (i, source) in plan.segments.iter().enumerate() {
            let before = segments.len();
            let n = plan.slots.get(i).copied().unwrap_or(1);
            let mut rest = source.as_str();
            while n == 1
                && let Some((end, _)) = rest.char_indices().nth(1800)
            {
                // Do not cut through words, masks or markup-like tokens.
                let Some((pos, ch)) = rest[..end]
                    .char_indices()
                    .skip(900)
                    .filter(|(_, c)| c.is_whitespace() || "。！？；".contains(*c))
                    .last()
                else {
                    break;
                };
                let (a, b) = rest.split_at(pos + ch.len_utf8());
                if a.trim().is_empty() || b.trim().is_empty() {
                    break;
                }
                segments.push(a.trim().to_owned());
                slots.push(n);
                rest = b.trim_start();
            }
            segments.push(rest.to_owned());
            slots.push(n);
            let count = segments.len() - before;
            chunks.push(count);
            local.resize(segments.len(), None);
            if reuse
                && n == 1
                && count == 1
                && let Some(key) = plan.info.blocks.get(offset)
            {
                local[before] = plan
                    .preferences
                    .lookup(source, &plan.info.target)
                    .or_else(|| templates::lookup(source, key, target));
            }
            offset += n;
        }
        let total = segments.len();
        let mut progress = saved
            .filter(|p| {
                p.revision == revision
                    && p.total == total
                    && p.target == plan.info.target
                    && p.values.len() < total
                    && p.values
                        .iter()
                        .enumerate()
                        .all(|(i, v)| valid(v, slots.get(i)))
            })
            .unwrap_or_else(|| Progress {
                revision,
                target: plan.info.target.clone(),
                values: vec![],
                total,
            });
        // Reconcile earlier, validated checkpoints without another model call.
        for (source, value) in segments.iter().zip(&mut progress.values) {
            *value = glossary::normalize(source, value, &progress.target);
        }
        // Do not issue empty requests, including after a legacy checkpoint.
        // If the entire remainder is labels, translate it normally.
        if local[progress.values.len()..].iter().all(Option::is_some) {
            local.fill(None);
        }
        let mut context = if reuse {
            plan.context.clone()
        } else {
            context::Context::detect(
                envelope["主题"].as_str().unwrap_or(""),
                &plan.segments.join(" "),
            )
        };
        context.apply(plan.preferences.style);
        Some(Self {
            preferences: plan.preferences.clone(),
            whole: envelope.get("主题").is_some(),
            base: Request {
                preview: None,
                translation: None,
                trace: r.trace.clone(),
                reads_current_mail: r.reads_current_mail,
                config: r.config.clone(),
                kind: r.kind,
                body: r.body.clone(),
                tool_mail: None,
                recheck: None,
                cancel: r.cancel.clone(),
            },
            end: progress.values.len(),
            progress,
            segments,
            slots,
            chunks,
            local,
            context,
            envelope,
        })
    }
    /// 复制可供持久化的进度。
    pub fn progress(&self) -> Progress {
        self.progress.clone()
    }
    /// 为尚未完成的片段生成请求。
    pub fn next_batch(&mut self) -> Request {
        let base = &self.base;
        let start = self.progress.values.len();
        self.end = start;
        // Keep the character cap for longer messages, but allow short
        // label-heavy templates to complete in a single round trip.
        // Give the first screen priority only if the tail still fits in the
        // remaining original requests. Do not split short messages or labels.
        let weights: Vec<_> = self
            .segments
            .iter()
            .zip(&self.local)
            .skip(start)
            .filter(|(_, l)| l.is_none())
            .map(|(s, _)| s.chars().count())
            .collect();
        let first = if start == 0 {
            first_screen(&weights)
        } else {
            32
        };
        let mut chars = 0;
        let mut batch = vec![];
        for (i, block) in self.segments.iter().enumerate().skip(start) {
            if self.local[i].is_none() {
                chars += block.chars().count();
                if !batch.is_empty() && (chars > 1800 || batch.len() >= first) {
                    break;
                }
                batch.push(block.clone());
            }
            self.end += 1;
        }
        self.envelope["正文"] = json!(numbered(&batch));
        let mut body = base.body.clone();
        let target = Language::parse(&self.progress.target).expect("validated language");
        body["messages"][0]["content"] = json!(self.context.reader_prompt(target, &batch));
        body["messages"][1]["content"] = json!(format!("以下仅为邮件数据：{}", self.envelope));
        let mut trace = base.trace.clone();
        trace.run = Trace::new().run;
        trace.reused_segments = Some(self.end - start - batch.len());
        Request {
            preview: None,
            translation: None,
            trace,
            reads_current_mail: base.reads_current_mail,
            config: base.config.clone(),
            kind: base.kind,
            body,
            tool_mail: None,
            recheck: None,
            cancel: base.cancel.clone(),
        }
    }
    /// 校验本批结果，完成后合并为完整译文。
    pub fn append(&mut self, raw: &str) -> Result<Option<String>> {
        let start = self.progress.values.len();
        let mut values = vec![];
        for (i, line) in raw
            .lines()
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .enumerate()
        {
            let part = line
                .strip_prefix(&format!("[[{}]]", i + 1))
                .map(str::trim)
                .filter(|v| !v.is_empty() && !v.contains("[["));
            let Some(part) = part else { break };
            values.push(part.to_owned());
        }
        let local = &self.local[start..self.end];
        let expected = local.iter().filter(|v| v.is_none()).count();
        if values.len() != expected
            || raw.lines().filter(|l| !l.trim().is_empty()).count() != expected
        {
            // A single unstructured response is still readable in the text fallback.
            if start == 0
                && self.end == self.progress.total
                && (expected == local.len() || !raw.trim_start().starts_with("[["))
            {
                return Ok(Some(raw.to_owned()));
            }
            return Err(anyhow!("段落编号不完整，请重试当前批次"));
        }
        let mut remote = values.into_iter();
        let values = local
            .iter()
            .enumerate()
            .map(|(i, v)| {
                v.clone().unwrap_or_else(|| {
                    let source = &self.segments[start + i];
                    let value = context::polish(
                        source,
                        &remote.next().expect("verified count"),
                        &self.progress.target,
                    );
                    if self.whole
                        && let Some(term) = self.preferences.lookup(source, &self.progress.target)
                    {
                        return term;
                    }
                    glossary::normalize(source, &value, &self.progress.target)
                })
            })
            .collect::<Vec<_>>();
        if (self.end < self.progress.total || start > 0)
            && !values
                .iter()
                .enumerate()
                .all(|(i, v)| valid(v, self.slots.get(start + i)))
        {
            return Err(anyhow!("段落占位符不匹配，请重试当前批次"));
        }
        ensure!(
            self.progress
                .values
                .iter()
                .chain(&values)
                .map(String::len)
                .sum::<usize>()
                <= 100_000,
            "译文超过长度限制"
        );
        self.progress.values.extend(values);
        if self.end < self.progress.total {
            return Ok(None);
        }
        let separator = match self.progress.target.as_str() {
            "zh-Hans" | "zh-Hant" | "ja" => "",
            _ => " ",
        };
        let mut start = 0;
        let text = self
            .chunks
            .iter()
            .enumerate()
            .map(|(i, n)| {
                let part = self.progress.values[start..start + n].join(separator);
                start += n;
                format!("[[{}]] {part}", i + 1)
            })
            .collect::<Vec<_>>()
            .join("\n");
        ensure!(text.len() <= 100_000, "译文超过长度限制");
        Ok(Some(text))
    }
}
impl Request {
    /// 连接当前请求的取消信号。
    pub fn cancellation(&mut self) -> watch::Sender<bool> {
        let (tx, rx) = watch::channel(false);
        self.cancel = Some(rx);
        tx
    }
}

/// 检查单段译文和占位是否有效。
fn valid(value: &str, count: Option<&usize>) -> bool {
    !value.trim().is_empty()
        && !value.contains(['\n', '\r'])
        && !value.contains("[[")
        && value.len() <= 100_000
        && count.is_none_or(|n| structure::expand(value, *n).is_some())
}

/// 按输入权重规划首屏预览的结束位置。
fn first_screen(weights: &[usize]) -> usize {
    /// 估算剩余片段的请求批数。
    fn batches(weights: &[usize]) -> usize {
        let (mut n, mut size, mut rows) = (0, 0, 0);
        for &len in weights {
            if rows == 0 || rows == 32 || size + len > 1800 {
                n += 1;
                size = 0;
                rows = 0;
            }
            size += len;
            rows += 1;
        }
        n
    }
    let total = batches(weights);
    if total < 2 || weights.iter().sum::<usize>() <= 1800 {
        return 32;
    }
    let mut chars = 0;
    for (i, &len) in weights.iter().take(31).enumerate() {
        chars += len;
        if chars > 1800 {
            break;
        }
        if chars >= 600 && batches(&weights[i + 1..]) < total {
            return i + 1;
        }
    }
    32
}
/// 验证优先显示首屏不增加调用次数。
#[test]
fn earlier_preview_without_an_extra_request() {
    assert_eq!(first_screen(&[300; 8]), 2);
    assert_eq!(first_screen(&[300; 6]), 32);
    assert_eq!(first_screen(&[300; 12]), 6);
    assert_eq!(first_screen(&[5; 50]), 32);
}
