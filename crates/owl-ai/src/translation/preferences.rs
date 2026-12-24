use super::*;

#[derive(Default, Clone, Copy, Debug, Eq, PartialEq, Serialize, Deserialize)]
pub enum TranslationStyle {
    #[default]
    Auto,
    Business,
    Technical,
    Natural,
}
impl TranslationStyle {
    pub const ALL: [Self; 4] = [Self::Auto, Self::Business, Self::Technical, Self::Natural];
    pub fn label(self) -> &'static str {
        match self {
            Self::Auto => "自动识别",
            Self::Business => "商务",
            Self::Technical => "技术",
            Self::Natural => "自然",
        }
    }
}
/// Explicitly curated whole labels only. No learning from mail or model output.
/// No personal mappings ever enter model instructions, logs or history.
#[derive(Default, Clone, Debug, Eq, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct TranslationPreferences {
    pub style: TranslationStyle,
    pub terms: String,
}
impl TranslationPreferences {
    pub fn is_default(&self) -> bool {
        self == &Self::default()
    }
    fn pairs(&self) -> impl Iterator<Item = (&str, &str)> {
        self.terms
            .split([';', '；'])
            .filter_map(|s| s.split_once('='))
            .map(|(a, b)| (a.trim(), b.trim()))
    }
    pub fn validated(self) -> Result<Self> {
        if self.terms.trim().is_empty() {
            return Ok(Self {
                style: self.style,
                ..Default::default()
            });
        }
        ensure!(self.terms.len() <= 4096, "词表过长");
        let mut seen = std::collections::HashSet::new();
        let allowed = |s: &str| {
            structure::safe(s)
                && s.chars().count() <= 48
                && s.chars()
                    .all(|c| c.is_alphabetic() || matches!(c, ' ' | '-' | '·' | '’'))
        };
        let mut rows = vec![];
        for row in self
            .terms
            .split([';', '；'])
            .filter(|s| !s.trim().is_empty())
        {
            let (a, b) = row
                .split_once('=')
                .ok_or_else(|| anyhow!("请按 中文=English 填写"))?;
            let (a, b) = (a.trim(), b.trim());
            ensure!(
                allowed(a)
                    && allowed(b)
                    && a.chars().any(|c| ('一'..='鿿').contains(&c))
                    && b.chars().any(|c| c.is_ascii_alphabetic())
                    && b.is_ascii(),
                "每侧限 48 字，请填写中英文短语，避免数字、链接与特殊符号"
            );
            ensure!(
                seen.insert(a.to_ascii_lowercase()) && seen.insert(b.to_ascii_lowercase()),
                "请去掉重复的中英文词条"
            );
            rows.push(format!("{a}={b}"));
        }
        ensure!(rows.len() <= 32, "最多支持 32 对固定译法");
        Ok(Self {
            terms: rows.join("；"),
            style: self.style,
        })
    }
    pub(super) fn lookup(&self, source: &str, target: &str) -> Option<String> {
        self.pairs().find_map(|(zh, en)| match target {
            "en" if source.trim() == zh => Some(en.to_owned()),
            "zh-Hans" if source.trim().eq_ignore_ascii_case(en) => Some(zh.to_owned()),
            _ => None,
        })
    }
}
#[test]
fn exact_local_dictionary_only() {
    let prefs = TranslationPreferences {
        terms: "工单中心=Support Center； 配置组 = Groups".into(),
        style: TranslationStyle::Technical,
    }
    .validated()
    .unwrap();
    assert_eq!(
        prefs.lookup("工单中心", "en").as_deref(),
        Some("Support Center")
    );
    assert_eq!(
        prefs.lookup("support center", "zh-Hans").as_deref(),
        Some("工单中心")
    );
    for s in ["回到工单中心", "{LINK1}工单中心", "工单中心-ABC"] {
        assert!(prefs.lookup(s, "en").is_none());
    }
    for s in [
        "地址=https://bad.invalid",
        "标签=Tag;代号=tag",
        "别名={LINK1}",
        "时间=3pm",
    ] {
        assert!(
            TranslationPreferences {
                terms: s.into(),
                ..Default::default()
            }
            .validated()
            .is_err()
        );
    }
    let s = Settings {
        translation: prefs.clone(),
        ..Default::default()
    };
    assert_eq!(
        Settings::decode(&serde_json::to_string(&s).unwrap())
            .unwrap()
            .translation,
        prefs
    );
}
