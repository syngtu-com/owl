//! 用本地译文映射提供段落内容及重译标识。
//! @author Andersen
use super::*;
/// 只读适配器，排版阶段不调用模型。
pub(super) struct Map(pub(super) crate::ai::TranslatedLayout);
impl owl_render::mail::translation::Translation for Map {
    /// 只替换已匹配的文字。
    fn apply(&self, runs: &mut [model::reading::Run]) -> bool {
        self.0.apply(runs)
    }
    /// 返回段落的原始标识。
    fn paragraph(&self, runs: &[model::reading::Run]) -> Vec<[u8; 32]> {
        self.0.paragraph(runs)
    }
}
#[cfg(test)]
mod tests {
    use super::{Arc, Body, Mail, Map, Node, model};
    use owl_render::mail::translation::labels;
    /// 创建尾部折叠检测的测试行。
    fn line(text: &str) -> Node {
        Node::Line(vec![model::reading::Run {
            text: text.into(),
            anchor: None,
            href: None,
            font: Default::default(),
        }])
    }
    /// 翻译后的链接文字只能映射到原始核验位置。
    #[test]
    fn translated_label_maps_only_to_its_verified_source_slot() {
        use crate::ai::{Language, TranslationPlan};
        let mut n = line("操作指南");
        let Node::Line(runs) = &mut n else { panic!() };
        runs[0].anchor = Some(3);
        let mail = Mail {
            body: "操作指南".into(),
            reading: Some(Arc::new(Body::Html(vec![n.clone()]))),
            ..Default::default()
        };
        let plan = TranslationPlan::for_mail(&mail, &mail.body, Language::English, false);
        let (info, body, _) = plan.finish("[[1]] Guide");
        let map = info.layout(&mail.body, &body).unwrap();
        let original = labels(&[n], &Map(map));
        assert_eq!(original.get(&(3, "Guide".into())).unwrap(), "操作指南");
        assert!(!original.contains_key(&(0, "Guide".into())));
    }
}
