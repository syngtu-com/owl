//! 仅供自动化测试使用的最小邮件夹具。
//! @author Andersen
use crate::model::{File, Mail};

/// 提供带本地附件的固定测试邮件集合。
pub fn letters() -> Vec<Mail> {
    let mut mails: Vec<_> = (0..3)
        .map(|i| Mail {
            id: format!("local-{i}"),
            name: "编辑部".into(),
            from: "editorial@example.com".into(),
            to: "recipient@example.invalid".into(),
            subject: format!("测试邮件 {i}"),
            body: "测试正文".into(),
            time: chrono::Local::now().timestamp() - i,
            ..Default::default()
        })
        .collect();
    mails[0].files = vec![
        File::new("测试.csv", vec![1]),
        File::new("印刷时间表.txt", vec![2]),
    ];
    mails
}
