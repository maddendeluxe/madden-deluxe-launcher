//! The one place network code lives.
//!
//! Most code that talks to a server goes through [`Http`] and takes
//! `&dyn Http`, so a test hands in a fake and never opens a socket. The real
//! implementation is [`UreqHttp`], a blocking client with a timeout on every
//! call, because a launcher that hangs on a dead server is indistinguishable
//! from a launcher that crashed. The Deluxe patch and release-file downloads
//! use `ureq` directly, through [`file_agent`] and [`text_agent`], which carry
//! the same limits. A text reply has a total
//! limit; a file download has none, only a limit on how long the server may
//! send nothing, so a large file on a slow line still finishes.
//!
//! No URL and no credential is defined here. Those belong to the feature that
//! uses them, beside the rules for what a reply means.

use std::io::Read;
use std::path::Path;
use std::time::Duration;

use crate::{Error, Result};

/// A reply the server actually sent, whatever its status.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HttpResponse {
    pub status: u16,
    pub body: String,
}

impl HttpResponse {
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// A HEAD reply: status and, when the server sent one, the `Content-Length`.
/// No body is read or returned, which is the point: confirming a
/// multi-gigabyte object is live and the size it claims to be should never
/// cost transferring it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct HttpHead {
    pub status: u16,
    pub content_length: Option<u64>,
}

impl HttpHead {
    pub fn is_success(&self) -> bool {
        (200..300).contains(&self.status)
    }
}

/// The network, as four calls.
///
/// A transport failure (no route, DNS, timeout, refused) is an `Err`. A reply
/// with an error status is an `Ok(HttpResponse)`, because the server said
/// something and the caller decides what a 409 or a 422 means.
pub trait Http: Send + Sync {
    /// GET a small text body, such as a manifest.
    fn get_text(&self, url: &str) -> Result<HttpResponse>;

    /// GET a large body straight to a file. Returns the bytes written. The
    /// file is created or truncated; the caller owns naming and cleanup.
    fn get_to_file(&self, url: &str, to: &Path) -> Result<u64>;

    /// [`Http::get_to_file`], but never more than `max` bytes are written: a
    /// body longer than that is cut off at `max + 1` bytes and refused, so a
    /// server that keeps sending cannot fill the disk. Returns the bytes
    /// written, at most `max`. The default fetches the whole body first and
    /// is only for clients that are not the network (a test's fake).
    fn get_to_file_capped(&self, url: &str, to: &Path, max: u64) -> Result<u64> {
        let n = self.get_to_file(url, to)?;
        if n > max {
            let _ = std::fs::remove_file(to);
            return Err(too_long(url, max));
        }
        Ok(n)
    }

    /// [`Http::get_to_file`] with an `Authorization: Bearer` header, for an
    /// endpoint that needs a login, such as the site's roster export. The
    /// token is never logged by this layer. The default refuses a token
    /// rather than silently dropping it, so an implementation that has not
    /// been taught to send one cannot look like it did.
    fn get_to_file_as(&self, url: &str, to: &Path, bearer: Option<&str>) -> Result<u64> {
        match bearer {
            None => self.get_to_file(url, to),
            Some(_) => Err(Error::PlainIo(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                format!("{url}: this HTTP client cannot send a bearer token"),
            ))),
        }
    }

    /// POST a JSON body. `bearer` becomes an `Authorization: Bearer` header
    /// and is never logged by this layer.
    fn post_json(&self, url: &str, body: &[u8], bearer: Option<&str>) -> Result<HttpResponse>;

    /// GET a small text body with an `Authorization: Bearer` header.
    fn get_text_as(&self, url: &str, bearer: Option<&str>) -> Result<HttpResponse> {
        match bearer {
            None => self.get_text(url),
            Some(_) => Err(Error::PlainIo(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                format!("{url}: this HTTP client cannot send a bearer token"),
            ))),
        }
    }

    /// DELETE, optionally with a bearer. Used to revoke this device's token.
    fn delete(&self, url: &str, bearer: Option<&str>) -> Result<HttpResponse> {
        let _ = bearer;
        Err(Error::PlainIo(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            format!("{url}: this HTTP client cannot DELETE"),
        )))
    }

    /// HEAD a URL: status and `Content-Length`, without transferring the
    /// body. For confirming a large published object (a multi-gigabyte
    /// zip) is reachable at the size it claims, where [`Http::get_text`]
    /// would work but would mean paying for the whole download just to
    /// read one header.
    ///
    /// The default falls back to [`Http::get_text`] and reports the body's
    /// own length as `content_length`, so an implementation written before
    /// this method existed (this crate's own test fakes, for example)
    /// keeps compiling and keeps working, only without the bandwidth
    /// saving; [`UreqHttp`] overrides this with a real HEAD request.
    fn head(&self, url: &str) -> Result<HttpHead> {
        let reply = self.get_text(url)?;
        Ok(HttpHead { status: reply.status, content_length: Some(reply.body.len() as u64) })
    }
}

fn too_long(url: &str, max: u64) -> Error {
    Error::PlainIo(std::io::Error::new(
        std::io::ErrorKind::InvalidData,
        format!("{url} sent more than the {max} bytes it was declared as; the download was stopped and removed"),
    ))
}

fn transport(url: &str, e: impl std::fmt::Display) -> Error {
    Error::PlainIo(std::io::Error::new(
        std::io::ErrorKind::NotConnected,
        format!("{url} could not be reached: {e}"),
    ))
}

/// A gateway error from GitHub (502, 503, 504) is usually gone a moment
/// later: seen 2026-12-16, a 504 from api.github.com for about 11 seconds
/// while its status page was all green. A GET for text is asked once more
/// after `pause`; any other reply, or a second gateway error, is returned as
/// it is.
pub fn once_more_after_a_gateway_error(
    pause: Duration,
    mut ask: impl FnMut() -> Result<HttpResponse>,
) -> Result<HttpResponse> {
    let first = ask()?;
    if matches!(first.status, 502..=504) {
        std::thread::sleep(pause);
        return ask();
    }
    Ok(first)
}

/// How long [`once_more_after_a_gateway_error`] waits in the real client.
const GATEWAY_PAUSE: Duration = Duration::from_secs(3);

/// The real client's time limits.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// To open the connection, for every request.
    pub connect: Duration,
    /// The whole of a text reply (release pages, API calls): small, so a
    /// server that trickles one is treated as down.
    pub text_total: Duration,
    /// For a file download, the longest the server may send nothing. There is
    /// no total: PenguinScreen2, a launcher update and the texture downloader
    /// are tens of megabytes, and a slow but steady line must finish them.
    pub file_stall: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self { connect: Duration::from_secs(10), text_total: Duration::from_secs(120), file_stall: Duration::from_secs(60) }
    }
}

/// A `ureq` agent for text replies: `limits.connect` and a total of
/// `limits.text_total`.
pub fn text_agent_with(user_agent: &str, limits: Limits) -> ureq::Agent {
    ureq::AgentBuilder::new().timeout_connect(limits.connect).timeout(limits.text_total).user_agent(user_agent).build()
}

/// A `ureq` agent for file downloads: `limits.connect` and a stall limit of
/// `limits.file_stall` on every read and write, with no total.
pub fn file_agent_with(user_agent: &str, limits: Limits) -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(limits.connect)
        .timeout_read(limits.file_stall)
        .timeout_write(limits.file_stall)
        .user_agent(user_agent)
        .build()
}

fn launcher_user_agent() -> String {
    format!("Madden Deluxe Launcher/{}", crate::build_version())
}

/// [`text_agent_with`] with the default limits and the launcher's name.
pub fn text_agent() -> ureq::Agent {
    text_agent_with(&launcher_user_agent(), Limits::default())
}

/// [`file_agent_with`] with the default limits and the launcher's name.
pub fn file_agent() -> ureq::Agent {
    file_agent_with(&launcher_user_agent(), Limits::default())
}

/// The real client.
#[derive(Debug)]
pub struct UreqHttp {
    agent: ureq::Agent,
    files: ureq::Agent,
}

impl UreqHttp {
    /// `user_agent` names the launcher and its version. Required rather than
    /// cosmetic: GitHub's API refuses a request with no User-Agent.
    pub fn new(user_agent: &str) -> Self {
        Self::with_limits(user_agent, Limits::default())
    }

    /// [`UreqHttp::new`] with other time limits (tests use short ones).
    pub fn with_limits(user_agent: &str, limits: Limits) -> Self {
        Self { agent: text_agent_with(user_agent, limits), files: file_agent_with(user_agent, limits) }
    }

    fn reply(url: &str, outcome: std::result::Result<ureq::Response, ureq::Error>) -> Result<HttpResponse> {
        match outcome {
            Ok(resp) => {
                let status = resp.status();
                let body = resp.into_string().map_err(|e| transport(url, e))?;
                Ok(HttpResponse { status, body })
            }
            // The server answered with an error status. That is a reply, and
            // the body usually says why.
            Err(ureq::Error::Status(status, resp)) => {
                let body = resp.into_string().unwrap_or_default();
                Ok(HttpResponse { status, body })
            }
            Err(ureq::Error::Transport(t)) => Err(transport(url, t)),
        }
    }
}

impl Http for UreqHttp {
    fn get_text(&self, url: &str) -> Result<HttpResponse> {
        once_more_after_a_gateway_error(GATEWAY_PAUSE, || Self::reply(url, self.agent.get(url).call()))
    }

    fn get_to_file(&self, url: &str, to: &Path) -> Result<u64> {
        let resp = match self.files.get(url).call() {
            Ok(resp) => resp,
            Err(ureq::Error::Status(status, _)) => {
                return Err(Error::PlainIo(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!("{url} answered {status}"),
                )))
            }
            Err(ureq::Error::Transport(t)) => return Err(transport(url, t)),
        };
        let mut file = std::fs::File::create(to).map_err(|source| Error::Io {
            path: to.to_path_buf(),
            source,
        })?;
        let mut reader = resp.into_reader();
        std::io::copy(&mut reader, &mut file).map_err(|source| Error::Io {
            path: to.to_path_buf(),
            source,
        })
    }

    fn get_to_file_capped(&self, url: &str, to: &Path, max: u64) -> Result<u64> {
        let resp = match self.files.get(url).call() {
            Ok(resp) => resp,
            Err(ureq::Error::Status(status, _)) => {
                return Err(Error::PlainIo(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!("{url} answered {status}"),
                )))
            }
            Err(ureq::Error::Transport(t)) => return Err(transport(url, t)),
        };
        let mut file = std::fs::File::create(to).map_err(|source| Error::Io { path: to.to_path_buf(), source })?;
        // One byte past the cap is read, so a body that is too long is told
        // apart from one exactly at it; nothing past that is read.
        let mut reader = resp.into_reader().take(max.saturating_add(1));
        let n = std::io::copy(&mut reader, &mut file).map_err(|source| Error::Io { path: to.to_path_buf(), source })?;
        if n > max {
            drop(file);
            let _ = std::fs::remove_file(to);
            return Err(too_long(url, max));
        }
        Ok(n)
    }

    fn get_to_file_as(&self, url: &str, to: &Path, bearer: Option<&str>) -> Result<u64> {
        let mut req = self.files.get(url);
        if let Some(token) = bearer {
            req = req.set("Authorization", &format!("Bearer {token}"));
        }
        let resp = match req.call() {
            Ok(resp) => resp,
            Err(ureq::Error::Status(status, _)) => {
                return Err(Error::PlainIo(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!("{url} answered {status}"),
                )))
            }
            Err(ureq::Error::Transport(t)) => return Err(transport(url, t)),
        };
        let mut file = std::fs::File::create(to).map_err(|source| Error::Io {
            path: to.to_path_buf(),
            source,
        })?;
        let mut reader = resp.into_reader();
        std::io::copy(&mut reader, &mut file).map_err(|source| Error::Io {
            path: to.to_path_buf(),
            source,
        })
    }

    fn post_json(&self, url: &str, body: &[u8], bearer: Option<&str>) -> Result<HttpResponse> {
        let mut req = self
            .agent
            .post(url)
            .set("Content-Type", "application/json")
            .set("Accept", "application/json");
        if let Some(token) = bearer {
            req = req.set("Authorization", &format!("Bearer {token}"));
        }
        Self::reply(url, req.send_bytes(body))
    }

    fn get_text_as(&self, url: &str, bearer: Option<&str>) -> Result<HttpResponse> {
        once_more_after_a_gateway_error(GATEWAY_PAUSE, || {
            let mut req = self.agent.get(url).set("Accept", "application/json");
            if let Some(token) = bearer {
                req = req.set("Authorization", &format!("Bearer {token}"));
            }
            Self::reply(url, req.call())
        })
    }

    fn delete(&self, url: &str, bearer: Option<&str>) -> Result<HttpResponse> {
        let mut req = self.agent.delete(url).set("Accept", "application/json");
        if let Some(token) = bearer {
            req = req.set("Authorization", &format!("Bearer {token}"));
        }
        Self::reply(url, req.call())
    }

    fn head(&self, url: &str) -> Result<HttpHead> {
        match self.agent.head(url).call() {
            Ok(resp) => {
                let status = resp.status();
                let content_length = resp.header("Content-Length").and_then(|v| v.parse::<u64>().ok());
                Ok(HttpHead { status, content_length })
            }
            Err(ureq::Error::Status(status, resp)) => {
                let content_length = resp.header("Content-Length").and_then(|v| v.parse::<u64>().ok());
                Ok(HttpHead { status, content_length })
            }
            Err(ureq::Error::Transport(t)) => Err(transport(url, t)),
        }
    }
}

/// A fake for tests: canned replies by URL, and a record of what was sent.
#[cfg(test)]
pub mod fake {
    use super::*;
    use std::collections::BTreeMap;
    use std::sync::Mutex;

    /// (url, body, bearer)
    pub type Post = (String, Vec<u8>, Option<String>);

    #[derive(Debug, Default)]
    pub struct FakeHttp {
        /// URL -> (status, body). A URL not listed is a transport failure.
        pub replies: BTreeMap<String, (u16, Vec<u8>)>,
        /// Every POST, in order: (url, body, bearer).
        pub posts: Mutex<Vec<Post>>,
        /// Every GET made through `get_text_as`, in order: (url, bearer).
        pub gets: Mutex<Vec<(String, Option<String>)>>,
        /// Every DELETE, in order: (url, bearer).
        pub deletes: Mutex<Vec<(String, Option<String>)>>,
    }

    impl FakeHttp {
        pub fn reply(mut self, url: &str, status: u16, body: impl AsRef<[u8]>) -> Self {
            self.replies.insert(url.to_string(), (status, body.as_ref().to_vec()));
            self
        }
    }

    impl Http for FakeHttp {
        fn get_text(&self, url: &str) -> Result<HttpResponse> {
            match self.replies.get(url) {
                Some((status, body)) => Ok(HttpResponse {
                    status: *status,
                    body: String::from_utf8_lossy(body).to_string(),
                }),
                None => Err(transport(url, "no route in the fake")),
            }
        }

        fn get_to_file(&self, url: &str, to: &Path) -> Result<u64> {
            match self.replies.get(url) {
                Some((status, body)) if (200..300).contains(status) => {
                    std::fs::write(to, body).map_err(|source| Error::Io {
                        path: to.to_path_buf(),
                        source,
                    })?;
                    Ok(body.len() as u64)
                }
                Some((status, _)) => Err(Error::PlainIo(std::io::Error::new(
                    std::io::ErrorKind::NotFound,
                    format!("{url} answered {status}"),
                ))),
                None => Err(transport(url, "no route in the fake")),
            }
        }

        fn post_json(&self, url: &str, body: &[u8], bearer: Option<&str>) -> Result<HttpResponse> {
            self.posts
                .lock()
                .unwrap()
                .push((url.to_string(), body.to_vec(), bearer.map(str::to_string)));
            self.get_text(url)
        }

        fn get_text_as(&self, url: &str, bearer: Option<&str>) -> Result<HttpResponse> {
            self.gets.lock().unwrap().push((url.to_string(), bearer.map(str::to_string)));
            match self.replies.get(url) {
                Some((status, body)) => Ok(HttpResponse { status: *status, body: String::from_utf8_lossy(body).into_owned() }),
                None => Err(transport(url, "no canned reply")),
            }
        }

        fn delete(&self, url: &str, bearer: Option<&str>) -> Result<HttpResponse> {
            self.deletes.lock().unwrap().push((url.to_string(), bearer.map(str::to_string)));
            match self.replies.get(url) {
                Some((status, body)) => Ok(HttpResponse { status: *status, body: String::from_utf8_lossy(body).into_owned() }),
                None => Err(transport(url, "no canned reply")),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::fake::FakeHttp;
    use super::*;

    #[test]
    fn the_fake_answers_get_with_bearer_and_delete_and_records_them() {
        let http = fake::FakeHttp::default().reply("https://b/v1/me", 200, r#"{"ok":true}"#);
        let r = http.get_text_as("https://b/v1/me", Some("tok")).unwrap();
        assert_eq!(r.status, 200);
        let d = http.delete("https://b/v1/me", Some("tok")).unwrap();
        assert_eq!(d.status, 200);
        assert!(http.get_text_as("https://b/nope", None).is_err(), "an unlisted URL is a transport failure");
        assert_eq!(http.gets.lock().unwrap()[0], ("https://b/v1/me".to_string(), Some("tok".to_string())));
        assert_eq!(http.deletes.lock().unwrap()[0], ("https://b/v1/me".to_string(), Some("tok".to_string())));
    }

    /// [`Http::head`]'s default falls back to [`Http::get_text`] and reports
    /// the body's length as `content_length`. `FakeHttp` never overrides
    /// `head`, so this is a test of the default itself, not of the fake.
    #[test]
    fn a_gateway_error_is_asked_once_more_and_nothing_else_is() {
        let pause = Duration::from_millis(1);
        for (replies, want_status, want_calls) in [
            (vec![504, 200], 200, 2),
            (vec![502, 503], 503, 2),
            (vec![200], 200, 1),
            (vec![404], 404, 1),
            (vec![500], 500, 1),
        ] {
            let mut calls = 0;
            let got = once_more_after_a_gateway_error(pause, || {
                calls += 1;
                Ok(HttpResponse { status: replies[calls - 1], body: String::new() })
            })
            .unwrap();
            assert_eq!((got.status, calls), (want_status, want_calls), "replies {replies:?}");
        }
        let mut calls = 0;
        let err = once_more_after_a_gateway_error(pause, || {
            calls += 1;
            Err(transport("http://127.0.0.1:9/", "unreachable"))
        });
        assert!(err.is_err());
        assert_eq!(calls, 1, "a transport error is not a gateway error");
    }

    #[test]
    fn heads_default_reports_the_bodys_length_and_status() {
        let http = FakeHttp::default().reply("https://x/thing.zip", 200, "twelve bytes");
        let head = http.head("https://x/thing.zip").unwrap();
        assert_eq!(head.status, 200);
        assert_eq!(head.content_length, Some(12));
        assert!(head.is_success());
    }

    #[test]
    fn heads_default_surfaces_a_non_success_status_without_erroring() {
        let http = FakeHttp::default().reply("https://x/gone.zip", 404, "");
        let head = http.head("https://x/gone.zip").unwrap();
        assert_eq!(head.status, 404);
        assert!(!head.is_success());
    }

    #[test]
    fn heads_default_is_a_transport_error_for_an_unknown_url() {
        let http = FakeHttp::default();
        let err = http.head("https://x/nowhere").unwrap_err();
        assert!(err.to_string().contains("nowhere"), "{err}");
    }

    /// A local server that sends `chunks` pieces of 100 bytes, `gap` apart,
    /// then stops. Returns the URL and the body length it declares.
    fn trickle(chunks: u64, gap: Duration) -> (String, u64) {
        use std::io::Write;
        let l = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = l.local_addr().unwrap().port();
        std::thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut b = [0u8; 4096];
            let _ = s.read(&mut b);
            let _ = write!(s, "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", chunks * 100);
            for _ in 0..chunks {
                if s.write_all(&[7u8; 100]).is_err() {
                    return;
                }
                let _ = s.flush();
                std::thread::sleep(gap);
            }
        });
        (format!("http://127.0.0.1:{port}/f"), chunks * 100)
    }

    fn short_limits() -> Limits {
        Limits { connect: Duration::from_secs(2), text_total: Duration::from_secs(1), file_stall: Duration::from_millis(800) }
    }

    #[test]
    fn a_slow_but_steady_file_download_outlasts_the_text_limit() {
        // 10 pieces 250 ms apart: about 2.5 s, past the 1 s text limit, while
        // the server is never silent for the 800 ms stall limit.
        let (url, len) = trickle(10, Duration::from_millis(250));
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("f");
        let http = UreqHttp::with_limits("test", short_limits());
        assert_eq!(http.get_to_file_capped(&url, &to, len).unwrap(), len);
        assert_eq!(std::fs::metadata(&to).unwrap().len(), len);
    }

    #[test]
    fn a_file_download_that_stalls_is_given_up() {
        // One piece, then 3 s of nothing before the next: past the stall limit.
        let (url, len) = trickle(3, Duration::from_secs(3));
        let dir = tempfile::tempdir().unwrap();
        let to = dir.path().join("f");
        let http = UreqHttp::with_limits("test", short_limits());
        let started = std::time::Instant::now();
        assert!(http.get_to_file_capped(&url, &to, len).is_err(), "a stalled download must fail");
        assert!(started.elapsed() < Duration::from_secs(3), "it gave up only after {:?}", started.elapsed());
    }

    #[test]
    fn the_direct_file_agent_gives_up_a_stalled_download() {
        // The Deluxe patch is read through file_agent: the same stall limit.
        let (url, _) = trickle(3, Duration::from_secs(3));
        let agent = file_agent_with("test", short_limits());
        let started = std::time::Instant::now();
        let read = agent.get(&url).call().map_err(|e| e.to_string()).and_then(|r| {
            let mut body = Vec::new();
            r.into_reader().read_to_end(&mut body).map(|_| body.len()).map_err(|e| e.to_string())
        });
        assert!(read.is_err(), "a stalled download must fail, got {read:?}");
        assert!(started.elapsed() < Duration::from_secs(3), "it gave up only after {:?}", started.elapsed());
    }
}
