//! 仅在工作线程建立指定邮箱的 TCP 隧道。目标主机由代理解析，失败时绝不改走直连。
//! @author Andersen
use super::*;
use hyper_util::client::proxy::matcher::Matcher;
use lettre::transport::smtp::{
    client::{AsyncSmtpConnection, AsyncTokioStream, TlsParameters},
    extension::ClientId,
};
use std::{
    io::{self, Read, Write},
    net::SocketAddr,
    pin::Pin,
    task::{Context as TaskContext, Poll},
};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};

/// 当前目标适用的代理。系统模式遵循系统和环境中的 HTTPS 代理及排除列表。
fn resolve(route: &Route, host: &str, port: u16) -> Result<Option<reqwest::Url>> {
    let url = match route {
        Route::Direct => return Ok(None),
        Route::Proxy(url) => url.clone(),
        Route::System => {
            let target = format!("https://{host}:{port}").parse()?;
            let Some(proxy) = Matcher::from_system().intercept(&target) else {
                return Ok(None);
            };
            ensure!(
                proxy.basic_auth().is_none() && proxy.raw_auth().is_none(),
                "暂不支持需要认证的邮件代理"
            );
            reqwest::Url::parse(&proxy.uri().to_string()).context("系统代理地址无效")?
        }
    };
    ensure!(
        url.username().is_empty()
            && url.password().is_none()
            && matches!(url.scheme(), "http" | "socks5" | "socks5h"),
        "邮件代理仅支持免认证 HTTP CONNECT 或 SOCKS5"
    );
    Ok(Some(url))
}

/// 只解析直连主机或代理本身。读、写及建连均有超时。
fn tcp(host: &str, port: u16) -> Result<TcpStream> {
    let socket = (host, port)
        .to_socket_addrs()?
        .find_map(|addr| TcpStream::connect_timeout(&addr, TIMEOUT).ok())
        .context("无法连接服务器")?;
    socket.set_read_timeout(Some(TIMEOUT))?;
    socket.set_write_timeout(Some(TIMEOUT))?;
    Ok(socket)
}

/// 不缓存握手后的服务器问候语，避免丢失 STARTTLS 前的首行。头部最多 16 KiB。
fn http(socket: &mut TcpStream, host: &str, port: u16) -> Result<()> {
    write!(
        socket,
        "CONNECT {host}:{port} HTTP/1.1\r\nHost: {host}:{port}\r\n\r\n"
    )?;
    let mut data = Vec::new();
    let deadline = std::time::Instant::now() + TIMEOUT;
    while !data.ends_with(b"\r\n\r\n") {
        ensure!(
            data.len() < 16384 && std::time::Instant::now() < deadline,
            "代理响应超时或过长"
        );
        let mut byte = [0];
        socket.read_exact(&mut byte)?;
        data.push(byte[0]);
    }
    let mut first = data
        .split(|b| *b == b'\r')
        .next()
        .unwrap_or_default()
        .split(|b| *b == b' ');
    ensure!(
        matches!(first.next(), Some(b"HTTP/1.0" | b"HTTP/1.1")) && first.next() == Some(b"200"),
        "HTTP 代理拒绝连接，请确认允许邮件端口"
    );
    Ok(())
}

/// SOCKS5 只提供免认证方法，发送域名类型而非在本机查询目标地址。
fn socks(socket: &mut TcpStream, host: &str, port: u16) -> Result<()> {
    let len = u8::try_from(host.len()).context("服务器域名过长")?;
    socket.write_all(&[5, 1, 0])?;
    let mut hello = [0; 2];
    socket.read_exact(&mut hello)?;
    ensure!(hello == [5, 0], "SOCKS5 代理不支持免认证连接");
    let mut request = vec![5, 1, 0, 3, len];
    request.extend_from_slice(host.as_bytes());
    request.extend_from_slice(&port.to_be_bytes());
    socket.write_all(&request)?;
    let mut header = [0; 4];
    socket.read_exact(&mut header)?;
    ensure!(
        header[..3] == [5, 0, 0],
        "SOCKS5 代理拒绝连接，请检查代理规则"
    );
    let size = match header[3] {
        1 => 4,
        4 => 16,
        3 => {
            let mut n = [0];
            socket.read_exact(&mut n)?;
            usize::from(n[0])
        }
        _ => anyhow::bail!("SOCKS5 返回了无效地址"),
    };
    socket.read_exact(&mut [0; 257][..size + 2])?;
    Ok(())
}

/// 代理握手只传递目标主机和端口，邮箱凭据要等到 TLS 验证成功才能使用。
fn tunnel(url: &reqwest::Url, host: &str, port: u16) -> Result<TcpStream> {
    let proxy = url
        .host_str()
        .context("代理地址缺失")?
        .trim_matches(['[', ']']);
    let proxy_port = url.port_or_known_default().unwrap_or(1080);
    let mut stream = tcp(proxy, proxy_port).context("无法连接代理，请检查地址和端口")?;
    match url.scheme() {
        "http" => http(&mut stream, host, port)?,
        "socks5" | "socks5h" => socks(&mut stream, host, port)?,
        _ => anyhow::bail!("不支持的代理协议"),
    }
    Ok(stream)
}

/// IMAP 调用方在返回的隧道上使用原始服务商域名校验证书。
pub(super) fn connect(route: &Route, host: &str, port: u16) -> Result<TcpStream> {
    match resolve(route, host, port)? {
        Some(url) => tunnel(&url, host, port),
        None => tcp(host, port).context("无法连接邮件服务器"),
    }
}

/// 在隐式加密端口将已验证证书的 TLS 连接适配到 lettre 的传输接口。
#[derive(Debug)]
struct Encrypted(tokio_native_tls::TlsStream<tokio::net::TcpStream>);
impl AsyncTokioStream for Encrypted {
    /// 仅报告实际连接的对端，不参与 TLS 域名验证。
    fn peer_addr(&self) -> io::Result<SocketAddr> {
        self.0.get_ref().get_ref().get_ref().peer_addr()
    }
}
impl AsyncRead for Encrypted {
    /// 转发加密流的异步读取。
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_read(cx, buf)
    }
}
impl AsyncWrite for Encrypted {
    /// 转发加密写入。
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut TaskContext<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        Pin::new(&mut self.0).poll_write(cx, buf)
    }
    /// 刷新待发送字节。
    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_flush(cx)
    }
    /// 正常关闭 TLS 流。
    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<io::Result<()>> {
        Pin::new(&mut self.0).poll_shutdown(cx)
    }
}

/// 只在已配置代理时接管投递，避免投递错误导致二次发送。
pub(super) fn send(
    route: &Route,
    host: &str,
    port: u16,
    a: &Account,
    auth: &MailAuth,
    message: &Message,
) -> Result<bool> {
    let Some(url) = resolve(route, host, port)? else {
        return Ok(false);
    };
    let tcp = tunnel(&url, host, port)?;
    smtp_session(tcp, host, port, SmtpAction::Deliver(a, auth, message))?;
    Ok(true)
}

/// 仅正式投递携带邮件，权限检查不能进入投递分支。
pub(super) enum SmtpAction<'a> {
    /// 仅测试加密连接。
    Connect,
    /// 授权检查只认证。
    Verify(&'a Account, &'a MailAuth),
    /// 用户确认的投递操作。
    Deliver(&'a Account, &'a MailAuth, &'a Message),
}

/// 复用 SMTP 对话。无凭据只检测 TLS，认证检查不携带信件，只有发送路径可提供信件。
pub(super) fn smtp_session(
    tcp: TcpStream,
    host: &str,
    port: u16,
    action: SmtpAction<'_>,
) -> Result<()> {
    tcp.set_nonblocking(true)?;
    let handle = tokio::runtime::Handle::try_current()?;
    handle.block_on(async {
        let connection = tokio::time::timeout(TIMEOUT, async {
            let socket = tokio::net::TcpStream::from_std(tcp)?;
            let hello = ClientId::default();
            let connection = if port == 587 {
                let mut conn =
                    AsyncSmtpConnection::connect_with_transport(Box::new(socket), &hello).await?;
                conn.starttls(TlsParameters::new(host.to_owned())?, &hello)
                    .await?;
                conn
            } else {
                let tls = tokio_native_tls::TlsConnector::from(native_tls::TlsConnector::new()?);
                let encrypted = tls.connect(host, socket).await?;
                AsyncSmtpConnection::connect_with_transport(Box::new(Encrypted(encrypted)), &hello)
                    .await?
            };
            Ok::<_, anyhow::Error>(connection)
        })
        .await
        .context("发信连接超时")??;
        complete_smtp(connection, action).await
    })
}
/// 连接已完成 TLS 握手。只有投递操作能发出信封和正文。
async fn complete_smtp(mut connection: AsyncSmtpConnection, action: SmtpAction<'_>) -> Result<()> {
    if let SmtpAction::Deliver(a, auth, _) | SmtpAction::Verify(a, auth) = action {
        let (secret, mechanisms): (&String, &[Mechanism]) = match auth {
            MailAuth::Password(code) => (code, &[Mechanism::Plain, Mechanism::Login]),
            MailAuth::Bearer(token) => (token, &[Mechanism::Xoauth2]),
        };
        tokio::time::timeout(
            TIMEOUT,
            connection.auth(
                mechanisms,
                &Credentials::new(a.email.clone(), secret.clone()),
            ),
        )
        .await
        .context("SMTP 认证超时")?
        .map_err(|_| anyhow!("SMTP 登录失败，请检查发信权限和授权状态"))?;
    }
    let SmtpAction::Deliver(_, _, message) = action else {
        let _ = tokio::time::timeout(Duration::from_secs(2), connection.quit()).await;
        return Ok(());
    };
    tokio::time::timeout(
        Duration::from_secs(120),
        connection.send(message.envelope(), &message.formatted()),
    )
    .await
    .context("发信超时，请先核对已发送邮件")?
    .map_err(|_| anyhow!("SMTP 投递未确认，请先核对已发送邮件"))?;
    let _ = tokio::time::timeout(Duration::from_secs(2), connection.quit()).await;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{net::TcpListener, thread};

    /// 本机模拟已建连的 SMTP 对话，校验认证后紧接 QUIT，不发送信封或正文。
    #[test]
    fn oauth_probe_stops_after_authentication() -> Result<()> {
        use std::io::{BufRead, BufReader};
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let addr = listener.local_addr()?;
        let worker = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            for (reply, expected) in [
                ("220 smtp.invalid", "EHLO "),
                ("250-smtp.invalid\r\n250 AUTH XOAUTH2", "AUTH XOAUTH2 "),
                ("235 authorized", "QUIT"),
            ] {
                write!(stream, "{reply}\r\n").unwrap();
                let mut cmd = String::new();
                reader.read_line(&mut cmd).unwrap();
                assert!(cmd.starts_with(expected));
            }
            stream.write_all(b"221 bye\r\n").unwrap();
        });
        let a = Account {
            email: "demo@example.invalid".into(),
            ..Default::default()
        };
        tokio::runtime::Runtime::new()?.block_on(async {
            let socket = tokio::net::TcpStream::connect(addr).await?;
            let conn =
                AsyncSmtpConnection::connect_with_transport(Box::new(socket), &ClientId::default())
                    .await?;
            complete_smtp(
                conn,
                SmtpAction::Verify(&a, &MailAuth::Bearer("test".into())),
            )
            .await
        })?;
        worker.join().unwrap();
        Ok(())
    }
    /// 只监听本机，验证代理收到域名而不是本地解析的地址。
    fn mock(
        scheme: &str,
        server: impl FnOnce(TcpStream) + Send + 'static,
    ) -> (Route, thread::JoinHandle<()>) {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let route = Route::Proxy(
            format!("{scheme}://{}", listener.local_addr().unwrap())
                .parse()
                .unwrap(),
        );
        (
            route,
            thread::spawn(move || {
                let (sock, _) = listener.accept().unwrap();
                sock.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
                server(sock);
            }),
        )
    }

    /// 仅消费代理响应，不丢失同一次读取中的 SMTP 问候。
    #[test]
    fn http_preserves_greeting_and_refuses_denial() {
        for status in [200, 403] {
            let (route, worker) = mock("http", move |mut socket| {
                let expected = b"CONNECT mx.invalid:587 HTTP/1.1\r\nHost: mx.invalid:587\r\n\r\n";
                let mut request = vec![0; expected.len()];
                socket.read_exact(&mut request).unwrap();
                assert_eq!(request, expected);
                write!(socket, "HTTP/1.1 {status} test\r\n\r\n220").unwrap();
            });
            let result = connect(&route, "mx.invalid", 587);
            if status == 200 {
                let mut greeting = [0; 3];
                result.unwrap().read_exact(&mut greeting).unwrap();
                assert_eq!(&greeting, b"220");
            } else {
                assert!(result.unwrap_err().to_string().contains("拒绝"));
            }
            worker.join().unwrap();
        }
    }

    /// 验证域名和大端端口，禁止代理协商额外身份验证。
    #[test]
    fn socks_remote_dns() {
        let (route, worker) = mock("socks5h", |mut socket| {
            let mut hello = [0; 3];
            socket.read_exact(&mut hello).unwrap();
            assert_eq!(hello, [5, 1, 0]);
            socket.write_all(&[5, 0]).unwrap();
            let mut body = [0; 17];
            socket.read_exact(&mut body).unwrap();
            assert_eq!(&body, b"\x05\x01\x00\x03\x0amx.invalid\x03\xe1");
            socket.write_all(&[5, 0, 0, 1, 127, 0, 0, 1, 0, 1]).unwrap();
        });
        connect(&route, "mx.invalid", 993).unwrap();
        worker.join().unwrap();
    }

    /// 服务器即使宣称能认证，拒绝 STARTTLS 也不能发送凭据。
    #[test]
    fn smtp_requires_tls_before_auth() {
        use std::io::{BufRead, BufReader};
        let (route, worker) = mock("http", |mut socket| {
            let mut reader = BufReader::new(socket.try_clone().unwrap());
            let mut line = String::new();
            loop {
                line.clear();
                assert!(reader.read_line(&mut line).unwrap() > 0);
                if line == "\r\n" {
                    break;
                }
            }
            socket
                .write_all(b"HTTP/1.1 200 OK\r\n\r\n220 smtp.invalid\r\n")
                .unwrap();
            line.clear();
            reader.read_line(&mut line).unwrap();
            assert!(line.starts_with("EHLO "));
            socket
                .write_all(b"250-smtp.invalid\r\n250 AUTH PLAIN LOGIN\r\n")
                .unwrap();
            line.clear();
            let _ = reader.read_line(&mut line);
            assert!(!line.starts_with("AUTH"));
        });
        let a = Account {
            email: "a@example.invalid".into(),
            ..Default::default()
        };
        let msg = Message::builder()
            .from(a.email.parse().unwrap())
            .to("b@example.invalid".parse().unwrap())
            .body(String::new())
            .unwrap();
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let _guard = rt.enter();
        assert!(
            send(
                &route,
                "mx.invalid",
                587,
                &a,
                &MailAuth::Password("mock".into()),
                &msg
            )
            .is_err()
        );
        worker.join().unwrap();
    }
}
