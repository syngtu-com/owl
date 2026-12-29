//! 按邮箱授权隔离只读目录。偏好仅保存目录摘要，已下载的邮件在本机缓存中保留定位。@author Andersen
use super::*;
use sync::{FolderSelection, folder_key, folder_label};

/// 不修改既有收信频率偏好，旧库缺省只读标准收信目录。
const MODULE_ID: &str = "owl.delivery.folders";

/// 更换登录授权后必须重新选择附加目录。
fn scope(key: &str, credential: &str) -> String {
    ModulePreferences::scope(&format!("{}:{key}{credential}", key.len()))
}

/// 损坏的目录计划不影响现有收信，不能扩大访问范围。
pub(super) async fn load(db: &store::Store) -> HashMap<String, FolderSelection> {
    let mut plans = ModulePreferences::new(db, MODULE_ID)
        .unwrap()
        .load::<HashMap<String, FolderSelection>>()
        .await
        .ok()
        .flatten()
        .unwrap_or_default();
    plans.retain(|_, p| {
        p.custom.len() <= 8
            && p.custom
                .iter()
                .all(|k| k.len() == 64 && k.bytes().all(|c| c.is_ascii_hexdigit()))
    });
    plans
}

impl Delivery {
    /// 快速检查不会清除最近一次完整检查的结果。计数仅统计本次下载，不代表服务器总数。
    pub(super) fn record_folders(&mut self, info: &mut sync::SyncInfo) {
        self.available = info.available.take().unwrap_or_default();
        let junk = info.results.iter().find(|r| r.folder == Folder::Spam);
        let state = match info.junk_hint() {
            Some("垃圾邮件文件夹不明确") => "ambiguous",
            Some(_) => "failed",
            None if junk.is_some() => "checked",
            None if info.discard.is_some() || info.sandbox_unavailable() => "failed",
            None => "missing",
        };
        self.folder_status = Some(json!({
            "junk": state,
            "downloaded": junk.map_or(0, |r| r.added),
            "skipped": junk.map_or(0, |r| r.skipped),
            "extraError": info.extra_hint().is_some(),
        }));
    }
}

impl Control {
    /// 只向当前调度任务提供绑定的选择。
    pub(crate) fn folders(&self, key: &str, credential: &str) -> FolderSelection {
        self.input
            .lock()
            .unwrap()
            .folders
            .get(&scope(key, credential))
            .cloned()
            .unwrap_or_default()
    }

    /// 清理旧授权，保留临时停用邮箱的偏好。由账户策略锁串行执行。
    pub(crate) async fn prune_folders(&self, db: &store::Store, p: &Profiles) -> Result<()> {
        let valid = p
            .accounts
            .iter()
            .filter_map(|a| {
                let key = a.key();
                p.vault.get(&key).map(|id| scope(&key, id))
            })
            .collect::<HashSet<_>>();
        let next = {
            let mut input = self.input.lock().unwrap();
            let len = input.folders.len();
            input.folders.retain(|k, _| valid.contains(k));
            if len == input.folders.len() {
                return Ok(());
            }
            input.folders.clone()
        };
        ModulePreferences::new(db, MODULE_ID)?.save(next).await
    }

    /// 选项必须来自该邮箱最近发现的安全目录或已选项，允许离线取消。禁止输入原始路径。
    async fn save_folders(
        &self,
        db: &store::Store,
        key: &str,
        id: &str,
        plan: FolderSelection,
        names: &[String],
    ) -> Result<()> {
        let old = self.folders(key, id);
        let mut seen = HashSet::new();
        ensure!(
            plan.custom.len() <= 8
                && plan.custom.iter().all(|k| seen.insert(k)
                    && (old.custom.contains(k) || names.iter().any(|n| folder_key(n) == *k))),
            "目录列表已更新，请重新选择"
        );
        let mut plans = self.input.lock().unwrap().folders.clone();
        if plan == FolderSelection::default() {
            plans.remove(&scope(key, id));
        } else {
            plans.insert(scope(key, id), plan);
        }
        ModulePreferences::new(db, MODULE_ID)?
            .save(plans.clone())
            .await?;
        self.input.lock().unwrap().folders = plans;
        Ok(())
    }

    /// 仅读取宿主上一次 LIST 的投影，不触发联网，不返回凭据和服务器路径。
    pub(crate) async fn folder_options(&self, s: &Session, key: &str) -> Result<Value> {
        let d = s.data.lock().await;
        sync_targets(&d.profiles, Some(key))?;
        let plan = self.folders(key, &d.profiles.vault[key]);
        let rows = s.deliveries.lock().unwrap();
        let names = rows
            .get(key)
            .into_iter()
            .flat_map(|r| &r.available)
            .map(|n| json!({"id":folder_key(n), "label":folder_label(n)}))
            .collect::<Vec<_>>();
        Ok(json!({"plan":plan, "names":names}))
    }

    /// 持有设置策略锁和账户锁，禁止与下载或单封补收并发。取消勾选不删除本地原信。
    pub(crate) async fn change_folders(
        &self,
        s: &Session,
        d: &Application,
        key: &str,
        plan: FolderSelection,
    ) -> Result<()> {
        let _guard = Guard::claim(&s.syncing)?;
        sync_targets(&d.profiles, Some(key))?;
        let names = {
            let rows = s.deliveries.lock().unwrap();
            let row = rows.get(key);
            ensure!(row.is_none_or(|r| r.recovering.is_none()), "操作正在进行");
            row.map(|r| r.available.clone()).unwrap_or_default()
        };
        self.save_folders(&d.db, key, &d.profiles.vault[key], plan.clone(), &names)
            .await?;
        if let Some(row) = s.deliveries.lock().unwrap().get_mut(key) {
            row.skipped.retain(|m| m.enabled(&plan));
            if row.skipped.len() != row.skipped_count {
                row.skipped_count = row.skipped.len();
                row.skipped_version += 1;
            }
            if let Some(status) = &mut row.folder_status {
                status["extraError"] = json!(false);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 心跳只传固定计数，轻量检查不冲掉完整检查的结果。服务器垃圾邮件不进入收件工作流。
    #[test]
    fn server_junk_status_is_private_and_separate() {
        let mut row = Delivery::default();
        let mut info = sync::SyncInfo::default();
        info.available = Some(vec!["private-folder".into()]);
        info.results.push(sync::FolderResult {
            folder: Folder::Spam,
            custom: false,
            added: 2,
            skipped: 1,
            error: None,
        });
        row.record_folders(&mut info);
        row.update_skipped(&mut sync::SyncInfo::default(), None);
        let view = row.view(i18n::Locale::DEFAULT);
        assert_eq!(
            view["folderStatus"],
            json!({"junk":"checked","downloaded":2,"skipped":1,"extraError":false})
        );
        assert!(!view.to_string().contains("private-folder"));
        info.results[0].error = Some("垃圾邮件文件夹不明确");
        row.record_folders(&mut info);
        assert_eq!(row.folder_status.as_ref().unwrap()["junk"], "ambiguous");
        let mails = [Folder::Spam, Folder::Archive, Folder::Trash].map(|folder| Mail {
            folder,
            unread: true,
            server_read_only: true,
            ..Mail::default()
        });
        assert_eq!(incoming_count(&mails, false, true), 0);
        assert!(mails.iter().all(|m| !m.can_scan()));
    }
    /// 凭据、账号与目录分别校验，伪造路径、重复和超限均不改变已有偏好。
    #[test]
    fn server_folders_scoped_and_revocable() -> Result<()> {
        let (db, _, _) = store::Store::open(std::path::Path::new(":memory:"))?;
        tokio::runtime::Runtime::new()?.block_on(async {
            let c = Control::load(&db).await;
            let names = (0..9).map(|i| format!("sample-{i}")).collect::<Vec<_>>();
            let mut p = FolderSelection {
                archive: true,
                trash: false,
                custom: vec![folder_key(&names[0])],
            };
            c.save_folders(&db, "a", "v", p.clone(), &names).await?;
            let c = Control::load(&db).await;
            assert!(c.folders("a", "v") == p);
            assert!(c.folders("b", "v") == FolderSelection::default());
            assert!(c.folders("a", "v2") == FolderSelection::default());
            for bad in [
                vec![names[0].clone()],
                vec![folder_key("Drafts")],
                vec![p.custom[0].clone(); 2],
                names.iter().map(|n| folder_key(n)).collect(),
            ] {
                p.custom = bad;
                assert!(
                    c.save_folders(&db, "a", "v", p.clone(), &names)
                        .await
                        .is_err()
                );
            }
            assert_eq!(c.folders("a", "v").custom, vec![folder_key(&names[0])]);
            c.save_folders(&db, "a", "v", FolderSelection::default(), &[])
                .await?;
            assert!(load(&db).await.is_empty());
            Ok(())
        })
    }
}
