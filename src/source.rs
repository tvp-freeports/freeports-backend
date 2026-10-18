//! Reading files from a source: a local directory or an `http(s)://` base URL.
//!
//! Every class of data has a fixed catalogue of relative file names, so a source never needs to
//! be listed — a plain static file host is enough (`docs/data-sources.md`).

use std::fmt;
use std::io::ErrorKind;
use std::time::Duration;

use crate::config::SourceLocation;

/// A file that exists but cannot be read, or a host that does not answer properly. A file that is
/// simply not there is not an error at this level: whether it may be missing is the caller's call.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FetchError {
    pub location: String,
    pub reason: String,
}

impl fmt::Display for FetchError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "cannot read `{}`: {}", self.location, self.reason)
    }
}

impl std::error::Error for FetchError {}

/// A source ready to read from.
pub struct Source {
    location: SourceLocation,
    client: reqwest::Client,
}

impl Source {
    pub fn new(location: SourceLocation) -> Self {
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(60))
            .build()
            .expect("the HTTP client builds with a timeout only");
        Self { location, client }
    }

    pub fn location(&self) -> &SourceLocation {
        &self.location
    }

    /// Where `relative` lives in this source, for messages and for `/data`.
    pub fn locate(&self, relative: &str) -> String {
        match &self.location {
            SourceLocation::LocalDir(dir) => dir.join(relative).display().to_string(),
            SourceLocation::HttpBase(base) => format!("{base}{relative}"),
        }
    }

    /// Whether the source itself exists. Only a local directory can be checked without knowing a
    /// file name; an HTTP base is checked through the files read from it.
    pub fn check(&self) -> Result<(), FetchError> {
        match &self.location {
            SourceLocation::LocalDir(dir) if !dir.is_dir() => Err(FetchError {
                location: dir.display().to_string(),
                reason: "no such directory".into(),
            }),
            _ => Ok(()),
        }
    }

    /// The bytes of `relative`, or `None` when the file is not there.
    pub async fn fetch(&self, relative: &str) -> Result<Option<Vec<u8>>, FetchError> {
        let location = self.locate(relative);
        let failed = |reason: String| FetchError {
            location: location.clone(),
            reason,
        };
        match &self.location {
            SourceLocation::LocalDir(dir) => match tokio::fs::read(dir.join(relative)).await {
                Ok(bytes) => Ok(Some(bytes)),
                Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
                Err(e) => Err(failed(e.to_string())),
            },
            SourceLocation::HttpBase(_) => {
                let response = self
                    .client
                    .get(&location)
                    .send()
                    .await
                    .map_err(|e| failed(describe_http_error(&e)))?;
                let status = response.status();
                if status == reqwest::StatusCode::NOT_FOUND {
                    return Ok(None);
                }
                if !status.is_success() {
                    return Err(failed(format!("the server answered {status}")));
                }
                let bytes = response
                    .bytes()
                    .await
                    .map_err(|e| failed(describe_http_error(&e)))?;
                Ok(Some(bytes.to_vec()))
            }
        }
    }
}

/// reqwest's own message stops at the outermost layer ("error sending request"); the cause that
/// says *why* — refused, timed out, bad certificate — is further down the chain.
fn describe_http_error(error: &reqwest::Error) -> String {
    let mut text = error.to_string();
    let mut cause = std::error::Error::source(error);
    while let Some(inner) = cause {
        text.push_str(": ");
        text.push_str(&inner.to_string());
        cause = inner.source();
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;
    use std::net::SocketAddr;

    /// Serves `dir` over HTTP on a free port; `/broken/*` answers 500.
    async fn serve(dir: &std::path::Path) -> SocketAddr {
        use axum::{Router, http::StatusCode, routing::get};
        let app = Router::new()
            .route(
                "/broken/{*rest}",
                get(|| async { StatusCode::INTERNAL_SERVER_ERROR }),
            )
            .fallback_service(tower_http::services::ServeDir::new(dir));
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let address = listener.local_addr().unwrap();
        tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
        address
    }

    fn local(dir: &std::path::Path) -> Source {
        Source::new(SourceLocation::LocalDir(dir.to_owned()))
    }

    fn http(address: SocketAddr, path: &str) -> Source {
        Source::new(SourceLocation::parse(&format!("http://{address}/{path}")).unwrap())
    }

    mod local_dir {
        use super::*;

        #[tokio::test]
        async fn reads_a_file_in_a_subdirectory() {
            let dir = tempfile::tempdir().unwrap();
            fs::create_dir(dir.path().join("lists")).unwrap();
            fs::write(dir.path().join("lists/lists.csv"), "Name\n").unwrap();
            let bytes = local(dir.path()).fetch("lists/lists.csv").await.unwrap();
            assert_eq!(bytes.as_deref(), Some(&b"Name\n"[..]));
        }

        #[tokio::test]
        async fn a_missing_file_is_none() {
            let dir = tempfile::tempdir().unwrap();
            assert_eq!(local(dir.path()).fetch("x.csv").await, Ok(None));
        }

        #[tokio::test]
        async fn a_directory_where_a_file_is_expected_is_an_error() {
            let dir = tempfile::tempdir().unwrap();
            fs::create_dir(dir.path().join("x.csv")).unwrap();
            let err = local(dir.path()).fetch("x.csv").await.unwrap_err();
            assert!(err.location.ends_with("x.csv"), "{err}");
        }

        #[test]
        fn check_refuses_a_missing_directory() {
            let err = local(std::path::Path::new("/nonexistent/out"))
                .check()
                .unwrap_err();
            assert_eq!(err.location, "/nonexistent/out");
        }

        #[test]
        fn check_accepts_an_existing_directory() {
            let dir = tempfile::tempdir().unwrap();
            assert_eq!(local(dir.path()).check(), Ok(()));
        }

        #[test]
        fn locate_joins_the_path() {
            assert_eq!(
                local(std::path::Path::new("/data/db")).locate("lists/lists.csv"),
                "/data/db/lists/lists.csv"
            );
        }
    }

    mod http_base {
        use super::*;

        #[tokio::test]
        async fn reads_a_file_under_the_base() {
            let dir = tempfile::tempdir().unwrap();
            fs::create_dir_all(dir.path().join("db/lists")).unwrap();
            fs::write(dir.path().join("db/lists/lists.csv"), "Name\n").unwrap();
            let address = serve(dir.path()).await;
            let bytes = http(address, "db").fetch("lists/lists.csv").await.unwrap();
            assert_eq!(bytes.as_deref(), Some(&b"Name\n"[..]));
        }

        #[tokio::test]
        async fn not_found_is_none() {
            let dir = tempfile::tempdir().unwrap();
            let address = serve(dir.path()).await;
            assert_eq!(http(address, "db").fetch("x.csv").await, Ok(None));
        }

        #[tokio::test]
        async fn a_server_error_is_an_error_with_the_status() {
            let dir = tempfile::tempdir().unwrap();
            let address = serve(dir.path()).await;
            let err = http(address, "broken").fetch("x.csv").await.unwrap_err();
            assert!(err.reason.contains("500"), "{err}");
            assert_eq!(err.location, format!("http://{address}/broken/x.csv"));
        }

        #[tokio::test]
        async fn an_unreachable_host_is_an_error_saying_why() {
            // Bind and drop: the port is free and nothing listens on it.
            let address = tokio::net::TcpListener::bind("127.0.0.1:0")
                .await
                .unwrap()
                .local_addr()
                .unwrap();
            let err = http(address, "db").fetch("x.csv").await.unwrap_err();
            assert!(err.reason.to_lowercase().contains("refused"), "{err}");
        }

        #[test]
        fn check_never_fails_for_a_url() {
            let s = Source::new(SourceLocation::parse("https://example.invalid/x").unwrap());
            assert_eq!(s.check(), Ok(()));
        }
    }
}
