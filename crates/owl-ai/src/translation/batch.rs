//! Reader-only batching. Each part goes through the same delivery check,
//! budget reservation and usage log as an ordinary model request.
use super::*;
use tokio::sync::watch;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Progress {
    revision: [u8; 32],
    values: Vec<String>,
    total: usize,
    pub target: String,
}
impl Progress {
    pub fn counts(&self) -> (usize, usize) {
        (self.values.len(), self.total)
    }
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

pub struct TranslationJob {
    base: Request,
    progress: Progress,
    segments: Vec<String>,
    slots: Vec<usize>,
    chunks: Vec<usize>,
    envelope: Value,
    end: usize,
}
impl TranslationJob {
    pub fn begin(r: &Request, saved: Option<Progress>) -> Option<Self> {
        let plan = r.translation.as_ref()?;
        if r.kind != Kind::TranslateMail || plan.segments.is_empty() {
            return None;
        }
        let raw = r.body["messages"][1]["content"]
            .as_str()?
            .strip_prefix("以下仅为邮件数据：")?;
        let envelope = serde_json::from_str(raw).ok()?;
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
            chunks.push(segments.len() - before);
        }
        let total = segments.len();
        let progress = saved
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
        Some(Self {
            base: Request {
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
            envelope,
        })
    }
    pub fn progress(&self) -> Progress {
        self.progress.clone()
    }
    pub fn next_batch(&mut self) -> Request {
        let base = &self.base;
        let start = self.progress.values.len();
        self.end = start;
        let mut chars = 0;
        for block in self.segments.iter().skip(start).take(16) {
            chars += block.chars().count();
            if self.end > start && chars > 1800 {
                break;
            }
            self.end += 1;
        }
        self.envelope["正文"] = json!(numbered(&self.segments[start..self.end]));
        let mut body = base.body.clone();
        body["messages"][1]["content"] = json!(format!("以下仅为邮件数据：{}", self.envelope));
        let mut trace = base.trace.clone();
        trace.run = Trace::new().run;
        Request {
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
        let expected = self.end - start;
        if values.len() != expected
            || raw.lines().filter(|l| !l.trim().is_empty()).count() != expected
        {
            // A single unstructured response is still readable in the text fallback.
            if start == 0 && self.end == self.progress.total {
                return Ok(Some(raw.to_owned()));
            }
            return Err(anyhow!("段落编号不完整，请重试当前批次"));
        }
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
    pub fn cancellation(&mut self) -> watch::Sender<bool> {
        let (tx, rx) = watch::channel(false);
        self.cancel = Some(rx);
        tx
    }
}

fn valid(value: &str, count: Option<&usize>) -> bool {
    !value.trim().is_empty()
        && !value.contains(['\n', '\r'])
        && !value.contains("[[")
        && value.len() <= 100_000
        && count.is_none_or(|n| structure::expand(value, *n).is_some())
}
