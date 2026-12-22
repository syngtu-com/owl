//! 仅在本地示例邮箱初始化时生成的虚构通信，可离线试用搜索、附件和回复。
use crate::model::{Account, File, Folder, Mail};
use chrono::Local;

pub fn letters() -> Vec<Mail> {
    let examples = [
        (
            "山野编辑部",
            "editorial",
            "秋季刊封面选片与印刷安排",
            "你好！\n\n昨天和编辑部一起看完了这一期的样片。大家都很喜欢清晨那张起雾的山谷，留白正好可以放刊名，想用它来做这期《山野》的封面。\n\n有两件事想请你帮忙确认。\n\n01    封面图能否保留原来的横向构图，让山脊一直延伸到封底？\n02    内页的两张黑白照片，我建议放在同一个跨页，你觉得呢？\n\n选片清单和印刷时间表都放在附件里了。周四下午我去印厂看打样，如果你有空，我们可以一起过去。\n\n山野编辑部",
        ),
        (
            "工作室行政部",
            "office",
            "回复：工作室搬迁时间确认",
            "新工作室的钥匙已经拿到了，周六上午九点在一楼集合。电梯已预约，桌面上的样书记得提前收好。",
        ),
        (
            "North Studio",
            "hello",
            "冬季驻留计划 · 入选通知",
            "很高兴邀请你参加本次驻留。我们为你预留了靠北窗的工位，第一周的活动安排将在月底发出。",
        ),
        (
            "摄影社",
            "photography",
            "周五的摄影分享会",
            "这次分享会放在二楼放映厅。你上次提到的那台幻灯机已经修好了，周五可以带几张底片来试试。",
        ),
        (
            "图书设计部",
            "design",
            "新书装帧方案第二稿",
            "根据上次的意见，我试了两种书脊的处理方式。个人更喜欢第二种，书名从侧面看更清楚。",
        ),
        (
            "南岸印务",
            "print",
            "打样报价单与纸张规格",
            "随信附上两种纸张的报价。米白色的书纸库存充足，本周内下单即可安排打样。",
        ),
        (
            "外拍项目组",
            "production",
            "下个月的外拍路线",
            "我把进山的路线重新走了一遍，溪边的木桥已经开放。建议多留半天给山顶的日落。",
        ),
        (
            "Frame Weekly",
            "weekly",
            "本周阅读｜在城市边缘散步",
            "这一期我们沿着废弃的铁轨向西走，记录那些被公园和街道包围的小工厂。",
        ),
        (
            "访谈制作组",
            "interviews",
            "访谈录音整理好了",
            "文字稿的时间码已经对齐，第三段有一处时间还需要核对，方便的时候帮我看一下。",
        ),
        (
            "展览筹备组",
            "exhibitions",
            "展览现场布置确认",
            "入口左手边的两面墙都可以挂画，我会带卷尺来现场确认尺寸。",
        ),
        (
            "票务中心",
            "tickets",
            "回程车票已订好",
            "回程发车时间已调整至下午四点，请提前到站检票。",
        ),
    ];
    let now = Local::now().timestamp();
    let mut mails: Vec<_> = examples
        .into_iter()
        .enumerate()
        .map(|(i, (name, user, title, body))| Mail {
            id: format!("local-{i}"),
            name: name.into(),
            from: format!("{user}@example.com"),
            to: Account::default().address().into(),
            subject: title.into(),
            body: body.into(),
            time: now
                - [
                    120, 1500, 4080, 8100, 17500, 31000, 82400, 90400, 172800, 193000, 293000,
                ][i],
            unread: matches!(i, 1 | 2 | 4 | 6 | 8),
            starred: matches!(i, 0 | 3 | 7),
            ..Mail::default()
        })
        .collect();
    mails[0].files = vec![
        File::new(
            "秋季刊选片清单.csv",
            "编号,位置,照片\n01,封面,雾中的山谷\n02,内页,溪流\n03,内页,归途\n"
                .as_bytes()
                .to_vec(),
        ),
        File::new(
            "印刷时间表.txt",
            "周四 14:00 印厂看样\n周五 10:00 最后校色\n下周一 09:00 开印"
                .as_bytes()
                .to_vec(),
        ),
    ];
    mails[5].files.push(File::new(
        "纸张报价.csv",
        "纸张,单价\n米白书纸,1.2\n纯质纸,1.5".as_bytes().to_vec(),
    ));
    mails[10].folder = Folder::Archive;
    mails
}
