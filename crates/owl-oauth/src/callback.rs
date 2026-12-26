//! 仅在本机回环地址接收当前浏览器登录的回调。
//! @author Andersen
use super::*;
use std::io::{ErrorKind, Read, Write};
use std::net::TcpStream;
/// 对照预期授权状态解析回调。
fn parse(request: &str, state: &str, host: &str) -> Option<Result<String>> {
    let mut lines = request.lines();
    let mut first = lines.next()?.split_whitespace();
    if first.next()? != "GET" {
        return None;
    }
    let query = first.next()?.strip_prefix("/?")?;
    let mut hosts = lines.take_while(|l| !l.is_empty()).filter_map(|l| {
        let (k, v) = l.split_once(':')?;
        k.eq_ignore_ascii_case("host").then(|| v.trim())
    });
    if hosts.next()? != host || hosts.next().is_some() {
        return None;
    }
    let mut got_state = None;
    let mut code = None;
    let mut denied = None;
    for (k, v) in url::form_urlencoded::parse(query.as_bytes()) {
        match k.as_ref() {
            "state" => {
                if got_state.replace(v).is_some() {
                    return None;
                }
            }
            "code" => {
                if code.replace(v).is_some() {
                    return None;
                }
            }
            "error" => denied = Some(diagnostics::message(&v)),
            _ => (),
        }
    }
    if got_state.as_deref() != Some(state) {
        return None;
    }
    if let Some(reason) = denied {
        return Some(Err(anyhow!(reason)));
    }
    Some(Ok(code.filter(|c| !c.is_empty())?.into_owned()))
}
/// 读取受限长度的本机请求。
fn read_request(conn: &mut TcpStream, state: &str, host: &str) -> Option<Result<String>> {
    conn.set_nonblocking(false).ok()?;
    conn.set_read_timeout(Some(Duration::from_millis(800)))
        .ok()?;
    conn.set_write_timeout(Some(Duration::from_secs(1))).ok()?;
    let start = Instant::now();
    let mut buf = [0u8; 16384];
    let mut n = 0;
    while start.elapsed() < Duration::from_secs(2) {
        let size = conn.read(&mut buf[n..]).ok()?;
        if size == 0 {
            return None;
        }
        n += size;
        if buf[..n].windows(4).any(|p| p == b"\r\n\r\n") {
            return parse(std::str::from_utf8(&buf[..n]).ok()?, state, host);
        }
    }
    None
}
/// 等待匹配当前登录流程的回调。
pub(super) fn wait(
    listener: &TcpListener,
    state: &str,
    redirect: &str,
    stop: &AtomicBool,
) -> Result<String> {
    listener.set_nonblocking(true)?;
    let host = redirect.trim_start_matches("http://").trim_end_matches('/');
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(300) {
        ensure!(!stop.load(Ordering::Relaxed), "已取消登录");
        let mut conn = match listener.accept() {
            Ok((stream, _)) => stream,
            Err(e) if e.kind() == ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(80));
                continue;
            }
            Err(e) => return Err(e.into()),
        };
        let result = read_request(&mut conn, state, host);
        let (status, msg) = match &result {
            Some(Ok(_)) => (
                "200 OK",
                "已收到授权，请回到 Owl 查看邮箱验证结果。可以关闭此页面。",
            ),
            Some(Err(_)) => ("200 OK", "未获得授权，请返回 Owl 重试。"),
            None => ("400 Bad Request", "此登录请求无效，请返回 Owl。"),
        };
        let _ = write!(
            conn,
            "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nContent-Security-Policy: default-src 'none'\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\n\r\n<!doctype html><title>Owl</title><h2>Owl</h2><p>{msg}</p>"
        );
        if let Some(result) = result {
            return result;
        }
    }
    bail!("登录超时，请重新发起授权")
}
#[cfg(test)]
mod tests {
    use super::*;
    /// 拒绝状态不符或用户取消的回调。
    #[test]
    fn reject_mismatched_callback_and_denial() {
        let check = |target: &str| {
            parse(
                &format!("GET {target} HTTP/1.1\r\nHost: localhost:123\r\n\r\n"),
                "ok",
                "localhost:123",
            )
        };
        for bad in [
            "/?code=a",
            "/?state=oops&code=b",
            "/?state=ok&state=ok&code=a",
            "/?state=ok&code=a&code=x",
            "/other?state=ok&code=a",
        ] {
            assert!(check(bad).is_none());
        }
        assert!(
            parse(
                "GET /?state=ok&code=test HTTP/1.1\r\nHost: invalid",
                "ok",
                "localhost"
            )
            .is_none()
        );
        assert!(check("/?state=ok&error=access_denied").unwrap().is_err());
        assert_eq!(
            check("/?code=abc%2B%3D&state=ok").unwrap().unwrap(),
            "abc+="
        );
    }
}
