//! 多目录收取的内存协议回放。只用合成信封和临时命令缓冲。
//! @author Andersen
use super::*;

/// 用内存会话测试 LIST、EXAMINE、头部和单封读取的完整指令顺序。
fn replay(
    replies: &str,
    plan: &FolderSelection,
    known: HashSet<String>,
) -> Result<(Vec<Mail>, SyncInfo, String)> {
    let wire = Arc::<std::sync::Mutex<Vec<u8>>>::default();
    let mut client = imap::Client::new(Replay {
        replies: io::Cursor::new(format!("* OK ready\r\na1 OK login\r\n{replies}").into_bytes()),
        wire: wire.clone(),
    });
    client.read_greeting()?;
    let mut session = client.login("test", "offline").map_err(|(e, _)| e)?;
    let (mail, info) = check_selected(
        &mut session,
        &mut None,
        Some(plan),
        &AtomicBool::new(false),
        || Ok(known),
    )?;
    let commands = String::from_utf8(wire.lock().unwrap().clone())?;
    assert_eq!(commands.matches(" LIST ").count(), 1);
    for blocked in [
        " SELECT ", " STORE ", " COPY ", " MOVE ", " EXPUNGE", " APPEND ", "BODY[]", " CREATE ",
        " DELETE ",
    ] {
        assert!(!commands.contains(blocked), "{commands}");
    }
    Ok((mail, info, commands))
}

/// 未改变的收件箱不阻止服务商垃圾邮件检查。相同 UID、主题或正文不能导致跨夹漏收。
#[test]
fn outlook_junk_preserves_duplicates_and_oversize_skip() -> Result<()> {
    let raw = "From: test@example.invalid\r\nSubject: Alert\r\nMessage-ID: <duplicate@example.invalid>\r\nContent-Type: text/html\r\n\r\n<img src='https://example.invalid/tracking'>";
    let n = raw.len();
    let response = format!(
        "* 1 EXISTS\r\n* OK [UIDVALIDITY 12] ok\r\na2 OK read\r\n\
         * 1 FETCH (UID 11 RFC822.SIZE {n} FLAGS ())\r\na3 OK heads\r\n\
         * LIST () \"/\" \"Junk Email\"\r\n* LIST (\\Sent) \"/\" \"Sent Items\"\r\na4 OK list\r\n\
         * 4 EXISTS\r\n* OK [UIDVALIDITY 12] ok\r\na5 OK junk\r\n\
         * 1 FETCH (UID 10 RFC822.SIZE {n} FLAGS (\\Deleted))\r\n\
         * 2 FETCH (UID 11 RFC822.SIZE {n} FLAGS (\\Flagged))\r\n\
         * 3 FETCH (UID 12 RFC822.SIZE {n} FLAGS (\\Seen))\r\n\
         * 4 FETCH (UID 13 RFC822.SIZE 20000000 FLAGS ())\r\na6 OK heads\r\n\
         * 3 FETCH (UID 12 BODY[] {{{n}}}\r\n{raw})\r\na7 OK body\r\n\
         * 2 FETCH (UID 11 BODY[] {{{n}}}\r\n{raw})\r\na8 OK body\r\n\
         a9 NO secret\r\n* 0 EXISTS\r\n* OK [UIDVALIDITY 4] ok\r\na10 OK sent\r\n"
    );
    let mut known = HashSet::from(["imap-12-11".to_owned()]);
    let (mail, info, commands) = replay(&response, &FolderSelection::default(), known.clone())?;
    assert_eq!(mail.len(), 2);
    assert_eq!(commands.matches("BODY.PEEK[]").count(), 2);
    assert!(!commands.contains("UID FETCH 10 ") && !commands.contains("UID FETCH 13 (UID BODY"));
    assert!(mail.iter().all(|m| m.folder == Folder::Spam
        && m.server_spam
        && m.server_read_only
        && m.spam_checked
        && m.wire_digest.is_some()));
    assert_eq!(mail[0].wire_digest, mail[1].wire_digest);
    assert_eq!(mail[1].id, "sent-Junk Email-12-11");
    assert!(!mail[0].unread && mail[1].unread && mail[1].starred);
    assert_eq!(info.results[1].added, 2);
    assert!(commands.contains("a5 EXAMINE \"Junk Email\""));
    assert!(info.images.is_empty() && info.discard.is_none() && info.junk_hint().is_none());
    let junk = info
        .snapshots
        .iter()
        .find(|s| s.kind == Folder::Spam)
        .unwrap();
    assert_eq!(junk.uids, HashSet::from([10, 11, 12, 13]));
    assert_eq!(junk.seen, HashSet::from([12]));
    assert_eq!(junk.first_uid, 1);
    assert_eq!(info.pending.len(), 1);
    let skipped = &info.pending[0];
    assert!(info.scanned_item(skipped) && skipped.allowed());
    let display = serde_json::to_value(skipped)?;
    assert_eq!(display["folder"], "Spam");
    assert_eq!(display["reason"], "large");
    assert_eq!(display["custom"], false);
    assert!(!display.to_string().contains("Junk Email"));
    known.extend(mail.into_iter().map(|m| m.id));
    let retry = format!(
        "{}a7 NO secret\r\n* 0 EXISTS\r\n* OK [UIDVALIDITY 4] ok\r\na8 OK sent\r\n",
        response.split_once("* 3 FETCH (UID 12 BODY").unwrap().0
    );
    let (rows, next, commands) = replay(&retry, &FolderSelection::default(), known)?;
    assert!(rows.is_empty() && next.pending[0].matches(skipped));
    assert!(!commands.contains("BODY.PEEK"));
    Ok(())
}

/// 显式用途优先，拒绝歧义、保留用途、私人子目录和不可选目录。
#[test]
fn junk_directory_resolution_is_unambiguous() -> Result<()> {
    for (list, expected, ambiguous) in [
        (
            "* LIST () \"/\" \"INBOX/Junk E-mail\"",
            Some("INBOX/Junk E-mail"),
            false,
        ),
        (
            "* LIST () \"/\" \"&V4NXPpCuTvY-\"",
            Some("&V4NXPpCuTvY-"),
            false,
        ),
        (
            "* LIST () \"/\" \"Spam\"\r\n* LIST (\\jUnK) \"/\" \"Mailbox/Bad\"",
            Some("Mailbox/Bad"),
            false,
        ),
        ("* LIST () \"/\" \"Private/Spam\"", None, false),
        ("* LIST (\\NOSELECT \\Junk) \"/\" \"Spam\"", None, false),
        ("* LIST (\\Junk) \"/\" \"INBOX\"", None, false),
        ("* LIST (\\Trash) \"/\" \"Spam\"", None, false),
        ("* LIST (\\Junk \\Trash) \"/\" \"Spam\"", None, true),
        (
            "* LIST () \"/\" \"Spam\"\r\n* LIST () \"/\" \"Junk\"",
            None,
            true,
        ),
        (
            "* LIST (\\Junk) \"/\" \"A\"\r\n* LIST (\\Junk) \"/\" \"B\"",
            None,
            true,
        ),
        (
            "* LIST (\\Junk) \"/\" \"A\"\r\n* LIST (\\Drafts) \"/\" \"A\"",
            None,
            true,
        ),
    ] {
        let response = format!(
            "* 0 EXISTS\r\na2 OK inbox\r\n{list}\r\na3 OK list\r\n* 0 EXISTS\r\na4 OK read\r\n"
        );
        let (_, info, commands) = replay(&response, &FolderSelection::default(), HashSet::new())?;
        assert_eq!(info.junk_hint().is_some(), ambiguous, "{list}");
        assert_eq!(
            commands.matches("EXAMINE").count(),
            1 + usize::from(expected.is_some()),
            "{commands}"
        );
        if let Some(name) = expected {
            assert!(commands.contains(&format!("EXAMINE \"{name}\"")));
        }
    }
    Ok(())
}

/// 附加目录只读且逐项授权，单个目录拒绝不能阻断其余目录，未列出的摘要不能直接读取。
#[test]
fn extra_directories_require_live_authorization() -> Result<()> {
    let raw = "From: test@example.invalid\r\nSubject: Test\r\n\r\nOK";
    let n = raw.len();
    let response = format!(
        "* 0 EXISTS\r\na2 OK inbox\r\n\
         * LIST (\\Junk) \"/\" \"Bulk\"\r\n* LIST (\\All) \"/\" \"Everything\"\r\n\
         * LIST (\\Drafts) \"/\" \"Working\"\r\n* LIST () \"/\" \"Trash\"\r\n\
         * LIST () \"/\" \"Archive\"\r\n* LIST () \"/\" \"Private\"\r\n\
         * LIST () \"/\" \"Invalid*\"\r\n* LIST () \"/\" \"Drafts\"\r\na3 OK list\r\n\
         a4 NO private-message\r\n* 0 EXISTS\r\na5 OK archive\r\n\
         * 0 EXISTS\r\na6 OK trash\r\n* 2 EXISTS\r\n* OK [UIDVALIDITY 3] uid\r\na7 OK custom\r\n\
         * 1 FETCH (UID 1 RFC822.SIZE {n} FLAGS ())\r\n* 2 FETCH (UID 2 RFC822.SIZE 22000000 FLAGS ())\r\na8 OK heads\r\n\
         * 1 FETCH (UID 1 BODY[] {{{n}}}\r\n{raw})\r\na9 OK body\r\na10 OK enrich\r\n"
    );
    let plan = FolderSelection {
        archive: true,
        trash: true,
        custom: ["Private", "Private", "Everything", "Drafts", "Unknown"]
            .map(folder_key)
            .into(),
    };
    let (mail, info, commands) = replay(&response, &plan, HashSet::new())?;
    assert_eq!(info.available.as_ref().unwrap(), &["Private"]);
    assert_eq!(info.junk_hint(), Some("垃圾邮件读取失败"));
    assert_eq!(info.extra_hint(), Some("附加文件夹不可用"));
    assert!(info.discard.is_none() && !info.status(0).contains("private-message"));
    assert_eq!(mail.len(), 1);
    assert!(mail[0].folder == Folder::Archive && mail[0].server_read_only && !mail[0].server_spam);
    let item = &info.pending[0];
    assert!(item.custom && item.enabled(&plan) && info.scanned_item(item));
    assert!(!item.enabled(&FolderSelection::default()));
    assert_eq!(commands.matches("EXAMINE").count(), 5);
    assert!(commands.contains("EXAMINE \"Private\""));
    let (_, other, commands) = replay(&response, &FolderSelection::default(), HashSet::new())?;
    assert!(!other.scanned_item(item));
    assert_eq!(commands.matches("EXAMINE").count(), 2);
    Ok(())
}

/// 修改版 UTF-7 只用于安全显示，去除换行和文本方向控制符，不改变选择摘要。
#[test]
fn labels_are_safe_and_keys_use_original_name() {
    assert_eq!(folder_label("A &- B/&V4NXPpCuTvY-"), "A & B/垃圾邮件");
    assert_eq!(folder_label("A\r\nB\u{202e}C"), "ABC");
    assert_ne!(folder_key("A &- B"), folder_key("A & B"));
    assert_eq!(folder_key("A &- B").len(), 64);
}

/// 重新选择时只承认原目录、角色及 UIDVALIDITY，全程不写入已读标记。
#[test]
fn skipped_junk_revalidates_role_before_recovery() -> Result<()> {
    let source = "* 0 EXISTS\r\na2 OK inbox\r\n* LIST (\\Junk) \"/\" \"Bulk\"\r\na3 OK list\r\n\
                * 1 EXISTS\r\n* OK [UIDVALIDITY 10] ok\r\na4 OK junk\r\n\
                * 1 FETCH (UID 9 FLAGS ())\r\na5 OK heads\r\na6 OK enrich\r\n";
    let (_, info, _) = replay(source, &FolderSelection::default(), HashSet::new())?;
    let skipped = &info.pending[0];
    let raw = "From: test@example.invalid\r\nSubject: Test\r\n\r\nHello";
    let n = raw.len();
    for (role, validity, allowed) in [
        ("Junk", 10, true),
        ("Trash", 10, false),
        ("Junk", 11, false),
    ] {
        let replies = format!(
            "* OK ready\r\na1 OK login\r\n* LIST (\\{role}) \"/\" \"Bulk\"\r\na2 OK list\r\n\
            * 1 EXISTS\r\n* OK [UIDVALIDITY {validity}] ok\r\na3 OK junk\r\n\
            * 1 FETCH (UID 9 RFC822.SIZE {n} FLAGS (\\Flagged))\r\na4 OK heads\r\n\
            * 1 FETCH (UID 9 BODY[]<0> {{{n}}}\r\n{raw})\r\na5 OK body\r\n"
        );
        let wire = Arc::<std::sync::Mutex<Vec<u8>>>::default();
        let mut client = imap::Client::new(Replay {
            replies: io::Cursor::new(replies.into_bytes()),
            wire: wire.clone(),
        });
        client.read_greeting()?;
        let mut session = client.login("test", "offline").map_err(|(e, _)| e)?;
        let (mail, info) = skipped.fetch(&mut session, HashSet::new(), &AtomicBool::new(false))?;
        let commands = String::from_utf8(wire.lock().unwrap().clone())?;
        assert_eq!(commands.contains("BODY.PEEK"), allowed);
        assert!(!commands.contains("STORE") && !commands.contains(" SELECT "));
        assert_eq!(info.obsolete, !allowed);
        assert_eq!(mail.len(), usize::from(allowed));
        if allowed {
            assert_eq!(mail[0].id, "sent-Bulk-10-9");
            assert!(
                mail[0].unread
                    && mail[0].starred
                    && mail[0].server_read_only
                    && mail[0].server_spam
                    && mail[0].spam_checked
                    && mail[0].wire_digest.is_some()
            );
            assert_eq!(mail[0].folder, Folder::Spam);
        }
    }
    Ok(())
}

/// 拒绝、断连、编号窗口不完整时，不得凭空清空先前的遗漏项或推断原信已移走。
#[test]
fn partial_junk_does_not_confirm_old_locations() -> Result<()> {
    let prefix = "* 0 EXISTS\r\na2 OK inbox\r\n* LIST (\\Junk) \"/\" \"Bulk\"\r\na3 OK list\r\n";
    let heads =
        "* 1 FETCH (UID 9 RFC822.SIZE 18000000 FLAGS ())\r\na5 OK heads\r\na6 OK enrich\r\n";
    let source = format!("{prefix}* 1 EXISTS\r\n* OK [UIDVALIDITY 10] ok\r\na4 OK junk\r\n{heads}");
    let (_, info, _) = replay(&source, &FolderSelection::default(), HashSet::new())?;
    let skipped = &info.pending[0];
    assert!(info.scanned_item(skipped));
    for (reply, discard) in [
        ("a4 NO private\r\n".into(), false),
        ("* UNKNOWN private\r\na4 OK junk\r\n".into(), true),
        (
            format!("* 2 EXISTS\r\n* OK [UIDVALIDITY 10] ok\r\na4 OK junk\r\n{heads}"),
            false,
        ),
    ] {
        let (_, next, _) = replay(
            &format!("{prefix}{reply}"),
            &FolderSelection::default(),
            HashSet::new(),
        )?;
        assert!(!next.scanned_item(skipped));
        assert!(next.snapshots.is_empty());
        assert_eq!(next.junk_hint(), Some("垃圾邮件读取失败"));
        assert_eq!(next.discard.is_some(), discard);
        assert!(!next.status(0).contains("private"));
    }
    Ok(())
}

/// 只使用最近五十封连续记录确定覆盖范围，下界前的历史邮件不参与位置推断。
#[test]
fn bounded_uid_window_excludes_older_messages() -> Result<()> {
    let mut response = String::from(
        "* 0 EXISTS\r\na2 OK inbox\r\n* LIST (\\Junk) \"/\" \"Bulk\"\r\na3 OK list\r\n* 100 EXISTS\r\n* OK [UIDVALIDITY 10] ok\r\na4 OK junk\r\n",
    );
    let mut known = HashSet::new();
    for seq in 51..=100 {
        let uid = seq * 2;
        response.push_str(&format!(
            "* {seq} FETCH (UID {uid} RFC822.SIZE 200 FLAGS ())\r\n"
        ));
        known.insert(format!("sent-Bulk-10-{uid}"));
    }
    response.push_str("a5 OK heads\r\n");
    let (mail, info, commands) = replay(&response, &FolderSelection::default(), known)?;
    assert!(commands.contains("FETCH 51:*") && !commands.contains("BODY.PEEK"));
    assert!(mail.is_empty());
    let window = &info.snapshots[0];
    assert_eq!(window.first_uid, 102);
    assert_eq!(window.uids.len(), 50);
    assert_eq!(window.kind, Folder::Spam);
    Ok(())
}

/// 轻量检查不列举附加目录；定期校准即使收件箱游标完全相同也必须检查垃圾邮件。
#[test]
fn full_scan_ignores_unchanged_inbox_stamp() -> Result<()> {
    let stamp = "* 0 EXISTS\r\n* OK [UIDVALIDITY 7] valid\r\n* OK [UIDNEXT 3] next\r\n";
    let response = format!(
        "* OK ready\r\na1 OK login\r\n{stamp}a2 OK inbox\r\n{stamp}a3 OK inbox\r\n\
        * LIST () \"/\" \"Junk\"\r\na4 OK list\r\n* 0 EXISTS\r\n* OK [UIDVALIDITY 8] valid\r\na5 OK junk\r\n"
    );
    let wire = Arc::<std::sync::Mutex<Vec<u8>>>::default();
    let mut client = imap::Client::new(Replay {
        replies: io::Cursor::new(response.into_bytes()),
        wire: wire.clone(),
    });
    client.read_greeting()?;
    let mut session = client.login("test", "offline").map_err(|(e, _)| e)?;
    let stop = AtomicBool::new(false);
    let mut previous = Some(Stamp(Some(7), Some(3), 0));
    let (_, quick) = check_selected(&mut session, &mut previous, None, &stop, || {
        panic!("不应读取数据库")
    })?;
    assert!(quick.results.is_empty() && quick.available.is_none());
    let (_, full) = check_selected(
        &mut session,
        &mut previous,
        Some(&FolderSelection::default()),
        &stop,
        || Ok(HashSet::new()),
    )?;
    assert_eq!(full.snapshots.len(), 2);
    let junk = &full.snapshots[1];
    assert_eq!(junk.kind, Folder::Spam);
    assert!(junk.uids.is_empty() && junk.first_uid == 1 && junk.validity == 8);
    let commands = String::from_utf8(wire.lock().unwrap().clone())?;
    assert_eq!(commands.matches(" LIST ").count(), 1);
    assert_eq!(commands.matches("EXAMINE \"Junk\"").count(), 1);
    Ok(())
}

/// 服务商返回的保留目录、重名、未知角色和编码后含方向控制字符的名称均不得勾选。
#[test]
fn custom_options_refuse_confusable_labels_and_special_roles() -> Result<()> {
    let response = "* 0 EXISTS\r\na2 OK inbox\r\n\
        * LIST () \"/\" \"Project\"\r\n* LIST () \"/\" \"project\"\r\n\
        * LIST () \"/\" \"&IC4-Private\"\r\n* LIST () \"/\" \"INBOX/Drafts\"\r\n\
        * LIST () \"/\" \"Nested/Trash\"\r\n* LIST (\\Unknown) \"/\" \"Hidden\"\r\n\
        * LIST (\\NoSelect) \"/\" \"Closed\"\r\n* LIST () \"/\" \"bad%name\"\r\n\
        * LIST (\\HasNoChildren) \"/\" \"&Ti0-\"\r\na3 OK list\r\n";
    let (_, info, commands) = replay(response, &FolderSelection::default(), HashSet::new())?;
    let available = info.available.unwrap();
    assert_eq!(available, ["&Ti0-"]);
    assert_eq!(folder_label(&available[0]), "中");
    assert_eq!(commands.matches("EXAMINE").count(), 1);
    Ok(())
}
