//! 先保存草稿，再尝试投递，最后记入已发送。投递成功后本地落盘失败不能触发重发。
//! @author Andersen
pub use crate::protocol::remote::normalize as inline_png;
pub use crate::protocol::sandbox;
pub use crate::protocol::{
    LayoutCache, MAX_BYTES, discovery, preview_html,
    remote::{PixelProof, Sources},
    test_imap, test_smtp, validate,
};
use crate::{
    model::{Account, Folder, Mail},
    protocol,
    store::Store,
};
use anyhow::Result;
use std::sync::Arc;
use tokio::runtime::Runtime;

/// 只有调试入口可以注册内置资源，邮件正文和用户配置不能开启模拟投递。
#[cfg(debug_assertions)]
pub struct OfflineMail {
    /// 判断开发账号和收发主机是否全部匹配。
    pub matches: fn(&str, &str, &str) -> bool,
    /// 用邮箱和原信标识读取模拟邮件。
    pub original: fn(&str, &str, &str) -> Option<&'static [u8]>,
    /// 读取指定地址的离线资源。
    pub image: protocol::remote::LocalImage,
}
/// 当前调试进程的模拟后端。
#[cfg(debug_assertions)]
static OFFLINE: std::sync::OnceLock<OfflineMail> = std::sync::OnceLock::new();

/// 安装仅在调试环境可用的离线回调。
#[cfg(debug_assertions)]
pub fn register_offline(mail: OfflineMail) {
    assert!(OFFLINE.set(mail).is_ok(), "重复注册本机邮件适配器");
}

/// 判断当前邮箱是否由模拟后端接管。
pub fn simulated(account: &Account) -> bool {
    #[cfg(debug_assertions)]
    {
        OFFLINE
            .get()
            .is_some_and(|m| (m.matches)(&account.email, &account.imap, &account.smtp))
    }
    #[cfg(not(debug_assertions))]
    {
        let _ = account;
        false
    }
}

/// 按原信身份恢复图片来源。
pub async fn image_sources(
    store: Store,
    rt: Arc<Runtime>,
    account: Account,
    id: String,
    message_id: String,
) -> Result<Sources> {
    #[cfg(debug_assertions)]
    if simulated(&account) {
        let provider = OFFLINE.get().expect("开发邮箱已注册");
        let raw = (provider.original)(&account.key(), &id, &message_id)
            .ok_or_else(|| anyhow::anyhow!("找不到匹配的离线原信"))?;
        return rt
            .spawn_blocking(move || Sources::local(raw, &message_id, provider.image))
            .await?;
    }
    let (location, credential) = store.original_location(account.clone(), id).await??;
    let route = store.mail_route(&account).await??;
    rt.spawn_blocking(move || {
        let secret = crate::oauth::load(&account, &credential, &route)?;
        protocol::remote::read_sources(&account, &route, &secret, &location, &message_id)
    })
    .await?
}

/// 本地保存和远程投递的独立结果。
pub struct Delivery {
    /// 草稿是否已持久化。
    pub saved: bool,
    /// 是否完成实际投递。
    pub delivered: bool,
    /// 供界面更新的邮件快照。
    pub message: Mail,
    /// 保存或发送阶段的失败原因。
    pub result: Result<()>,
}

/// 先保存草稿，仅在明确发送时进入投递流程。
pub async fn save(
    store: Store,
    rt: Arc<Runtime>,
    account: Account,
    credential: Option<String>,
    mut m: Mail,
    send: bool,
) -> Delivery {
    let mut delivered = false;
    let mut saved = false;
    let result: Result<()> = async {
        store.save_draft(&account, &m).await??;
        m.owner = account.key();
        saved = true;
        if send {
            for file in &mut m.files {
                if file.bytes.is_none() {
                    file.bytes = Some(Arc::new(store.data(file.clone()).await??))
                }
            }
            let mut outgoing = m.clone();
            outgoing.markdown = None;
            let a = account.clone();
            let route = if simulated(&a) {
                crate::network::Route::Direct
            } else {
                store.mail_route(&a).await??
            };
            rt.spawn_blocking(move || {
                #[cfg(debug_assertions)]
                if simulated(&a) {
                    anyhow::ensure!(a.email == outgoing.from, "模拟发件人与邮箱不一致");
                    // 完整构造 MIME 并校验附件，但不打开凭据库和网络连接。
                    protocol::build(&outgoing)?;
                    return Ok(());
                }
                let password = crate::oauth::load(
                    &a,
                    &credential.ok_or_else(|| {
                        anyhow::anyhow!("请在邮箱管理中为 {} 登录或保存授权码", a.email)
                    })?,
                    &route,
                )?;
                protocol::send(&a, &password, &outgoing, &route)
            })
            .await??;
            delivered = true;
            m.markdown = None;
            m.folder = Folder::Sent;
            m.awaiting_confirmation = false;
            store.put(&account, &m).await??;
        }
        Ok(())
    }
    .await;

    if saved {
        for file in &mut m.files {
            file.bytes = None;
        }
    }
    Delivery {
        saved,
        delivered,
        message: m,
        result,
    }
}
