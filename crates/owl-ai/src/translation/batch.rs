//! Reader-only batching. Each part goes through the same delivery check,
//! budget reservation and usage log as an ordinary model request.
use super::*;
use tokio::sync::watch;

#[derive(Clone)]
pub struct Progress {
    revision: [u8; 32],
    values: Vec<String>,
    total: usize,
}
impl Progress {
    pub fn counts(&self) -> (usize, usize) {
        (self.values.len(), self.total)
    }
    pub fn preview(&self, plan: &TranslationPlan) -> TranslatedLayout {
        TranslatedLayout::new(
            plan.segments
                .iter()
                .zip(&self.values)
                .map(|(s, t)| (s.as_str(), t.as_str())),
        )
    }
}

pub struct TranslationJob {
    base: Request,
    progress: Progress,
    segments: Vec<String>,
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
        let revision = stamp(&format!("{}:{}", r.config.usage_id(), r.body));
        let total = plan.segments.len();
        let progress = saved
            .filter(|p| p.revision == revision && p.values.len() < total)
            .unwrap_or_else(|| Progress {
                revision,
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
            segments: plan.segments.clone(),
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
        self.progress.values.extend(values);
        if self.end < self.progress.total {
            return Ok(None);
        }
        let text = self
            .progress
            .values
            .iter()
            .enumerate()
            .map(|(i, v)| format!("[[{}]] {v}", i + 1))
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
