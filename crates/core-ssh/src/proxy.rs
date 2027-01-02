//! Reaching a host through a SOCKS5 (RFC 1928) or HTTP CONNECT (RFC 9110) proxy.
//!
//! The proxy only carries bytes. Host keys are checked on the inside as always, so it can't
//! read or change a session. Names are resolved by the proxy, not here.

use std::future::Future;
use std::net::IpAddr;
use std::pin::Pin;
use std::task::{Context, Poll};

use core_domain::{Hostname, Port, Proxy, ProxyKind};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt, ReadBuf},
    net::TcpStream,
    sync::oneshot,
};

/// Longest answer accepted from an HTTP proxy.
const MAX_HTTP_ANSWER: usize = 8 * 1024;

/// Send every key at once. By default the system holds it back until the one before has been
/// confirmed, which adds a whole round trip. Only speed is lost if a system refuses.
pub(crate) fn at_once(tcp: &TcpStream) {
    let _ = tcp.set_nodelay(true);
}

/// Connect to `host:port`, through the proxy if there is one. The caller sets the timeout.
pub(crate) async fn dial(
    proxy: Option<&Proxy>,
    host: &Hostname,
    port: Port,
) -> Result<TcpStream, String> {
    let Some(proxy) = proxy else {
        let tcp = TcpStream::connect((host.as_str(), port.get()))
            .await
            .map_err(|e| e.to_string())?;
        at_once(&tcp);
        return Ok(tcp);
    };
    let mut tcp = TcpStream::connect((proxy.host.as_str(), proxy.port.get()))
        .await
        .map_err(|e| format!("the proxy {proxy} can't be reached: {e}"))?;
    at_once(&tcp);
    match proxy.kind {
        ProxyKind::Socks5 => socks5(&mut tcp, host.as_str(), port.get()).await,
        ProxyKind::Http => http_connect(&mut tcp, host.as_str(), port.get()).await,
    }
    .map_err(|why| format!("the proxy {proxy} {why}"))?;
    Ok(tcp)
}

/// A connection that ends when `Keep` is dropped without a word. russh goes on in the background
/// when nobody waits for it any more, for as long as the server sends something or just stays.
pub(crate) struct Line<S> {
    stream: S,
    // One for each direction: they wait at the same time, maybe in two tasks.
    reading: End,
    writing: End,
}

pub(crate) struct Keep([oneshot::Sender<()>; 2]);

impl Keep {
    pub(crate) fn it(self) {
        for side in self.0 {
            let _ = side.send(());
        }
    }
}

struct End {
    given_up: Option<oneshot::Receiver<()>>,
    over: bool,
}

impl End {
    fn is_reached(&mut self, cx: &mut Context<'_>) -> bool {
        if let Some(given_up) = &mut self.given_up
            && let Poll::Ready(said) = Pin::new(given_up).poll(cx)
        {
            self.given_up = None;
            self.over = said.is_err();
        }
        self.over
    }
}

impl<S> Line<S> {
    pub(crate) fn new(stream: S) -> (Self, Keep) {
        let side = || {
            let (keep, given_up) = oneshot::channel();
            let end = End {
                given_up: Some(given_up),
                over: false,
            };
            (keep, end)
        };
        let ((keep_reading, reading), (keep_writing, writing)) = (side(), side());
        let line = Self {
            stream,
            reading,
            writing,
        };
        (line, Keep([keep_reading, keep_writing]))
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Line<S> {
    fn poll_read(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &mut ReadBuf<'_>,
    ) -> Poll<std::io::Result<()>> {
        if self.reading.is_reached(cx) {
            return Poll::Ready(Ok(())); // nothing read: the end
        }
        Pin::new(&mut self.stream).poll_read(cx, buf)
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Line<S> {
    fn poll_write(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<std::io::Result<usize>> {
        if self.writing.is_reached(cx) {
            return Poll::Ready(Err(std::io::ErrorKind::BrokenPipe.into()));
        }
        Pin::new(&mut self.stream).poll_write(cx, buf)
    }

    fn poll_flush(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        if self.writing.is_reached(cx) {
            return Poll::Ready(Err(std::io::ErrorKind::BrokenPipe.into()));
        }
        Pin::new(&mut self.stream).poll_flush(cx)
    }

    fn poll_shutdown(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.stream).poll_shutdown(cx)
    }
}

fn broken(e: std::io::Error) -> String {
    format!("closed the connection: {e}")
}

async fn socks5<S>(s: &mut S, host: &str, port: u16) -> Result<(), String>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    // Version 5, one method: no sign-in.
    s.write_all(&[5, 1, 0]).await.map_err(broken)?;
    let mut hello = [0; 2];
    s.read_exact(&mut hello).await.map_err(broken)?;
    match hello {
        [5, 0] => {}
        [5, _] => return Err("asks for a name and password, which Acorn doesn't support".into()),
        _ => return Err("doesn't speak SOCKS5".into()),
    }

    let mut request = vec![5, 1, 0];
    match host.parse() {
        Ok(IpAddr::V4(ip)) => {
            request.push(1);
            request.extend(ip.octets());
        }
        Ok(IpAddr::V6(ip)) => {
            request.push(4);
            request.extend(ip.octets());
        }
        Err(_) => {
            let len = u8::try_from(host.len()).map_err(|_| "can't take a name this long")?;
            request.extend([3, len]);
            request.extend(host.as_bytes());
        }
    }
    request.extend(port.to_be_bytes());
    s.write_all(&request).await.map_err(broken)?;

    let mut head = [0; 4];
    s.read_exact(&mut head).await.map_err(broken)?;
    match head[1] {
        0 => {}
        2 => return Err("doesn't allow this connection".into()),
        3 | 4 => return Err("can't reach the host".into()),
        5 => return Err("was refused by the host".into()),
        code => return Err(format!("failed with code {code}")),
    }
    // The address it used. Of no interest, but it has to be read away.
    let rest = match head[3] {
        1 => 4,
        4 => 16,
        3 => usize::from(s.read_u8().await.map_err(broken)?),
        _ => return Err("gave an answer that makes no sense".into()),
    };
    let mut skip = vec![0; rest + 2];
    s.read_exact(&mut skip).await.map_err(broken)?;
    Ok(())
}

async fn http_connect<S>(s: &mut S, host: &str, port: u16) -> Result<(), String>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let to = if host.contains(':') {
        format!("[{host}]:{port}")
    } else {
        format!("{host}:{port}")
    };
    s.write_all(format!("CONNECT {to} HTTP/1.1\r\nHost: {to}\r\n\r\n").as_bytes())
        .await
        .map_err(broken)?;
    // One byte at a time: whatever follows the empty line already belongs to SSH.
    let mut answer = Vec::new();
    while !answer.ends_with(b"\r\n\r\n") {
        if answer.len() >= MAX_HTTP_ANSWER {
            return Err("gave an answer that never ends".into());
        }
        answer.push(s.read_u8().await.map_err(broken)?);
    }
    let answer = String::from_utf8_lossy(&answer);
    let mut words = answer.split_whitespace();
    let http = words.next().is_some_and(|w| w.starts_with("HTTP/1."));
    match words.next().and_then(|c| c.parse::<u16>().ok()) {
        Some(200..=299) if http => Ok(()),
        Some(407) if http => {
            Err("asks for a name and password, which Acorn doesn't support".into())
        }
        Some(code) if http => Err(format!("refused with status {code}")),
        _ => Err("doesn't speak HTTP".into()),
    }
}

#[cfg(test)]
mod tests {
    use tokio::io::duplex;

    use super::*;

    /// The other side neither sends nor takes anything more.
    #[tokio::test]
    async fn a_line_that_is_given_up_ends_in_both_directions() {
        let (ours, _theirs) = duplex(8);
        let (line, keep) = Line::new(ours);
        let (mut reads, mut writes) = tokio::io::split(line);
        let reading = tokio::spawn(async move { reads.read(&mut [0; 8]).await });
        let writing = tokio::spawn(async move { writes.write_all(&[0; 64]).await });
        tokio::task::yield_now().await;
        drop(keep);
        assert_eq!(reading.await.unwrap().unwrap(), 0);
        assert!(writing.await.unwrap().is_err());

        let (ours, mut theirs) = duplex(8);
        let (mut line, keep) = Line::new(ours);
        keep.it();
        line.write_all(b"on").await.unwrap();
        theirs.read_exact(&mut [0; 2]).await.unwrap();
    }

    /// Plays the proxy: expects `asks` and gives `answers`, one after the other.
    async fn play<const N: usize>(
        http: bool,
        host: &str,
        script: [(&[u8], &[u8]); N],
    ) -> Result<Vec<u8>, String> {
        let (mut us, mut proxy) = duplex(64 * 1024);
        let server = async move {
            for (asks, answers) in script {
                let mut got = vec![0; asks.len()];
                proxy.read_exact(&mut got).await.unwrap();
                assert_eq!(got, asks);
                proxy.write_all(answers).await.unwrap();
            }
        };
        let client = async {
            if http {
                http_connect(&mut us, host, 22).await?;
            } else {
                socks5(&mut us, host, 22).await?;
            }
            let mut left = Vec::new();
            us.read_to_end(&mut left).await.unwrap();
            Ok(left)
        };
        tokio::join!(client, server).0
    }

    #[tokio::test]
    async fn socks5_leaves_the_first_bytes_of_ssh_alone() {
        let ok = b"\x05\x00\x00\x01\x00\x00\x00\x00\x00\x00SSH-2.0-x";
        let by_name = b"\x05\x01\x00\x03\x03web\x00\x16";
        let left = play(
            false,
            "web",
            [(b"\x05\x01\x00", b"\x05\x00"), (by_name, ok)],
        )
        .await;
        assert_eq!(left.unwrap(), b"SSH-2.0-x");

        let by_ip = b"\x05\x01\x00\x01\x0a\x00\x00\x01\x00\x16";
        let named = b"\x05\x00\x00\x03\x02ab\x00\x00SSH";
        let left = play(
            false,
            "10.0.0.1",
            [(b"\x05\x01\x00", b"\x05\x00"), (by_ip, named)],
        );
        assert_eq!(left.await.unwrap(), b"SSH");
    }

    #[tokio::test]
    async fn socks5_says_what_went_wrong() {
        let sign_in = play(false, "web", [(b"\x05\x01\x00", b"\x05\xff")]).await;
        assert!(sign_in.unwrap_err().contains("name and password"));
        let other = play(false, "web", [(b"\x05\x01\x00", b"HT")]).await;
        assert!(other.unwrap_err().contains("SOCKS5"));
        let refused = b"\x05\x05\x00\x01\x00\x00\x00\x00\x00\x00";
        let by_name = b"\x05\x01\x00\x03\x03web\x00\x16";
        let r = play(
            false,
            "web",
            [(b"\x05\x01\x00", b"\x05\x00"), (by_name, refused)],
        );
        assert!(r.await.unwrap_err().contains("refused"));
    }

    #[tokio::test]
    async fn http_connect_reads_only_its_own_answer() {
        let ask = b"CONNECT web:22 HTTP/1.1\r\nHost: web:22\r\n\r\n";
        let ok = b"HTTP/1.1 200 Connection established\r\nVia: x\r\n\r\nSSH-2.0-x";
        assert_eq!(play(true, "web", [(ask, ok)]).await.unwrap(), b"SSH-2.0-x");

        let v6 = b"CONNECT [::1]:22 HTTP/1.1\r\nHost: [::1]:22\r\n\r\n";
        let ok = b"HTTP/1.0 200 OK\r\n\r\n";
        assert_eq!(play(true, "::1", [(v6, ok)]).await.unwrap(), b"");

        for (answer, says) in [
            (&b"HTTP/1.1 407 Auth\r\n\r\n"[..], "name and password"),
            (b"HTTP/1.1 403 No\r\n\r\n", "403"),
            (b"SSH-2.0-OpenSSH\r\n\r\n", "HTTP"),
            (b"HTTP/1.1 200 OK\r\n", "closed"),
            (&[b'a'; MAX_HTTP_ANSWER + 1], "never ends"),
        ] {
            let why = play(true, "web", [(ask, answer)]).await.unwrap_err();
            assert!(why.contains(says), "{why}");
        }
    }

    /// russh sets this only on connections it opens itself. Without it, Enter waits a whole
    /// round trip until the letter before it is confirmed.
    #[tokio::test]
    async fn a_key_never_waits_for_the_one_before() {
        let server = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let port = Port::new(server.local_addr().unwrap().port()).unwrap();
        let here = Hostname::new("127.0.0.1").unwrap();
        let direct = dial(None, &here, port).await.unwrap();
        assert!(direct.nodelay().unwrap(), "straight to the server");

        let proxy = Proxy {
            kind: ProxyKind::Http,
            host: here.clone(),
            port,
        };
        let answer = async {
            let _first = server.accept().await.unwrap();
            let (mut tcp, _) = server.accept().await.unwrap();
            tcp.write_all(b"HTTP/1.1 200 OK\r\n\r\n").await.unwrap();
            tcp
        };
        let (through, _tcp) = tokio::join!(dial(Some(&proxy), &here, port), answer);
        assert!(through.unwrap().nodelay().unwrap(), "through a proxy");
    }
}
