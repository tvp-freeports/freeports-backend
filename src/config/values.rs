//! The value types of the settings and their grammars.
//!
//! Every tier hands these parsers the same raw text — a YAML number is turned into its text before
//! it gets here — so a value means the same thing whichever tier it came from. A parser returns the
//! reason a value is invalid in words; the caller adds which setting and which tier.

use std::fmt;
use std::net::IpAddr;
use std::num::NonZeroUsize;
use std::path::PathBuf;

/// Where one class of data is read from (`docs/data-sources.md`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceLocation {
    /// A local directory. A relative path is relative to the working directory.
    LocalDir(PathBuf),
    /// An `http(s)://` base URL, always ending in `/` so a relative file name can be appended.
    HttpBase(String),
}

impl SourceLocation {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            return Err("a source cannot be empty".into());
        }
        let lower = trimmed.to_ascii_lowercase();
        for scheme in ["http://", "https://"] {
            if let Some(rest) = lower.strip_prefix(scheme) {
                if rest.trim_matches('/').is_empty() {
                    return Err(format!("the URL has no host after `{scheme}`"));
                }
                let mut base = trimmed.to_owned();
                if !base.ends_with('/') {
                    base.push('/');
                }
                return Ok(Self::HttpBase(base));
            }
        }
        if let Some((scheme, _)) = trimmed.split_once("://") {
            return Err(format!(
                "`{scheme}://` is not a supported scheme: a source is a local directory or an \
                 http:// or https:// URL"
            ));
        }
        Ok(Self::LocalDir(PathBuf::from(trimmed)))
    }
}

impl fmt::Display for SourceLocation {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::LocalDir(path) => write!(f, "{}", path.display()),
            Self::HttpBase(url) => f.write_str(url),
        }
    }
}

/// Origins allowed to call the API from a browser.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub enum CorsOrigins {
    /// `*`: every origin.
    #[default]
    Any,
    /// Exactly these origins; empty means no cross-origin call is allowed.
    List(Vec<String>),
}

impl CorsOrigins {
    pub fn parse(raw: &[String]) -> Result<Self, String> {
        let origins: Vec<String> = raw.iter().map(|o| o.trim().to_owned()).collect();
        if origins.iter().any(|o| o == "*") {
            return if origins.len() == 1 {
                Ok(Self::Any)
            } else {
                Err("`*` already allows every origin and cannot be combined with others".into())
            };
        }
        for origin in &origins {
            parse_origin(origin)?;
        }
        Ok(Self::List(origins))
    }
}

/// An origin is `scheme://host[:port]` — no path, not even a trailing `/`, because browsers
/// compare it with the `Origin` header byte for byte.
fn parse_origin(origin: &str) -> Result<(), String> {
    let rest = ["http://", "https://"]
        .iter()
        .find_map(|scheme| origin.strip_prefix(scheme))
        .ok_or_else(|| {
            format!("`{origin}` is not an origin: it must start with http:// or https://")
        })?;
    if rest.is_empty() {
        return Err(format!("`{origin}` has no host"));
    }
    if rest.contains('/') {
        return Err(format!(
            "`{origin}` is not an origin: it must be scheme://host[:port], with no path or trailing `/`"
        ));
    }
    Ok(())
}

/// How many worker threads serve requests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Threads {
    /// One per available CPU.
    Auto,
    Fixed(NonZeroUsize),
}

impl Threads {
    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        if trimmed.eq_ignore_ascii_case("auto") {
            return Ok(Self::Auto);
        }
        trimmed
            .parse::<NonZeroUsize>()
            .map(Self::Fixed)
            .map_err(|_| "expected a positive integer or `auto`".into())
    }

    /// The number of threads to start.
    pub fn count(self) -> usize {
        match self {
            Self::Fixed(n) => n.get(),
            Self::Auto => std::thread::available_parallelism().map_or(1, NonZeroUsize::get),
        }
    }
}

/// How much the node logs, with the level names of the `freeports` command.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Verbosity {
    Silent,
    Error,
    Warn,
    Info,
    Debug,
    Trace,
}

impl Verbosity {
    const ALL: [Self; 6] = [
        Self::Silent,
        Self::Error,
        Self::Warn,
        Self::Info,
        Self::Debug,
        Self::Trace,
    ];

    pub const DEFAULT: Self = Self::Info;

    pub fn name(self) -> &'static str {
        match self {
            Self::Silent => "silent",
            Self::Error => "error",
            Self::Warn => "warn",
            Self::Info => "info",
            Self::Debug => "debug",
            Self::Trace => "trace",
        }
    }

    pub fn parse(raw: &str) -> Result<Self, String> {
        let trimmed = raw.trim();
        Self::ALL
            .into_iter()
            .find(|v| v.name().eq_ignore_ascii_case(trimmed))
            .ok_or_else(|| "expected one of silent, error, warn, info, debug, trace".to_owned())
    }

    /// The level `-v` given `verbose` times and `-q` given `quiet` times select: the net offset
    /// applied to the default, clamped to the range. The two flags are independent dials.
    pub fn from_counts(verbose: u8, quiet: u8) -> Self {
        let index = Self::DEFAULT as i32 + i32::from(verbose) - i32::from(quiet);
        Self::ALL[index.clamp(0, Self::ALL.len() as i32 - 1) as usize]
    }
}

pub fn parse_host(raw: &str) -> Result<IpAddr, String> {
    raw.trim()
        .parse()
        .map_err(|_| "expected an IP address, such as 0.0.0.0, 127.0.0.1 or ::".into())
}

pub fn parse_port(raw: &str) -> Result<u16, String> {
    raw.trim()
        .parse()
        .map_err(|_| "expected an integer between 0 and 65535 (0: any free port)".into())
}

/// The public URL of a format repository, used only to build links.
pub fn parse_formats_repo_url(raw: &str) -> Result<String, String> {
    let trimmed = raw.trim();
    let lower = trimmed.to_ascii_lowercase();
    match ["http://", "https://"]
        .iter()
        .find_map(|scheme| lower.strip_prefix(scheme))
    {
        Some(rest) if !rest.trim_matches('/').is_empty() => {
            Ok(trimmed.trim_end_matches('/').to_owned())
        }
        Some(_) => Err("the URL has no host".into()),
        None => Err("expected an http:// or https:// URL".into()),
    }
}

pub fn parse_cache_dir(raw: &str) -> Result<PathBuf, String> {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return Err("a directory cannot be empty".into());
    }
    Ok(PathBuf::from(trimmed))
}

#[cfg(test)]
mod tests {
    use super::*;

    mod source_location {
        use super::*;

        #[test]
        fn a_plain_path_is_a_local_directory() {
            assert_eq!(
                SourceLocation::parse("/data/out"),
                Ok(SourceLocation::LocalDir("/data/out".into()))
            );
            assert_eq!(
                SourceLocation::parse("relative/dir"),
                Ok(SourceLocation::LocalDir("relative/dir".into()))
            );
        }

        #[test]
        fn surrounding_spaces_are_ignored() {
            assert_eq!(
                SourceLocation::parse("  out  "),
                Ok(SourceLocation::LocalDir("out".into()))
            );
        }

        #[test]
        fn http_and_https_are_base_urls_with_a_trailing_slash() {
            assert_eq!(
                SourceLocation::parse("https://example.org/data"),
                Ok(SourceLocation::HttpBase("https://example.org/data/".into()))
            );
            assert_eq!(
                SourceLocation::parse("http://example.org/data/"),
                Ok(SourceLocation::HttpBase("http://example.org/data/".into()))
            );
        }

        #[test]
        fn the_scheme_is_case_insensitive_and_the_rest_kept_as_written() {
            assert_eq!(
                SourceLocation::parse("HTTPS://Example.org/Data"),
                Ok(SourceLocation::HttpBase("HTTPS://Example.org/Data/".into()))
            );
        }

        #[test]
        fn a_url_without_host_is_rejected() {
            assert!(SourceLocation::parse("https://").is_err());
            assert!(SourceLocation::parse("http:///").is_err());
        }

        #[test]
        fn other_schemes_are_rejected_by_name() {
            let err = SourceLocation::parse("s3://bucket/out").unwrap_err();
            assert!(err.contains("s3://"), "{err}");
        }

        #[test]
        fn empty_is_rejected() {
            assert!(SourceLocation::parse("").is_err());
            assert!(SourceLocation::parse("   ").is_err());
        }

        #[test]
        fn display_gives_back_the_location() {
            assert_eq!(
                SourceLocation::parse("https://e.org/x")
                    .unwrap()
                    .to_string(),
                "https://e.org/x/"
            );
            assert_eq!(SourceLocation::parse("out").unwrap().to_string(), "out");
        }
    }

    mod cors_origins {
        use super::*;

        fn strings(items: &[&str]) -> Vec<String> {
            items.iter().map(|s| s.to_string()).collect()
        }

        #[test]
        fn a_lone_star_is_any() {
            assert_eq!(CorsOrigins::parse(&strings(&["*"])), Ok(CorsOrigins::Any));
        }

        #[test]
        fn star_with_others_is_rejected() {
            assert!(CorsOrigins::parse(&strings(&["*", "https://a.org"])).is_err());
        }

        #[test]
        fn origins_are_kept_in_order() {
            assert_eq!(
                CorsOrigins::parse(&strings(&["https://a.org", "http://localhost:5173"])),
                Ok(CorsOrigins::List(strings(&[
                    "https://a.org",
                    "http://localhost:5173"
                ])))
            );
        }

        #[test]
        fn an_empty_list_allows_nobody() {
            assert_eq!(CorsOrigins::parse(&[]), Ok(CorsOrigins::List(vec![])));
        }

        #[test]
        fn an_origin_needs_a_scheme() {
            assert!(CorsOrigins::parse(&strings(&["a.org"])).is_err());
        }

        #[test]
        fn an_origin_has_no_path_nor_trailing_slash() {
            assert!(CorsOrigins::parse(&strings(&["https://a.org/"])).is_err());
            assert!(CorsOrigins::parse(&strings(&["https://a.org/app"])).is_err());
        }

        #[test]
        fn an_origin_needs_a_host() {
            assert!(CorsOrigins::parse(&strings(&["https://"])).is_err());
        }
    }

    mod threads {
        use super::*;

        #[test]
        fn auto_in_any_case() {
            assert_eq!(Threads::parse("auto"), Ok(Threads::Auto));
            assert_eq!(Threads::parse("AUTO"), Ok(Threads::Auto));
        }

        #[test]
        fn a_positive_integer() {
            assert_eq!(
                Threads::parse("4"),
                Ok(Threads::Fixed(NonZeroUsize::new(4).unwrap()))
            );
        }

        #[test]
        fn zero_negative_and_words_are_rejected() {
            for raw in ["0", "-1", "four", "", "1.5"] {
                assert!(Threads::parse(raw).is_err(), "{raw}");
            }
        }

        #[test]
        fn count_is_the_fixed_number_or_at_least_one() {
            assert_eq!(Threads::parse("3").unwrap().count(), 3);
            assert!(Threads::Auto.count() >= 1);
        }
    }

    mod verbosity {
        use super::*;

        #[test]
        fn every_name_in_any_case() {
            for v in Verbosity::ALL {
                assert_eq!(Verbosity::parse(v.name()), Ok(v));
                assert_eq!(Verbosity::parse(&v.name().to_uppercase()), Ok(v));
            }
        }

        #[test]
        fn an_unknown_name_lists_the_valid_ones() {
            let err = Verbosity::parse("loud").unwrap_err();
            assert!(err.contains("silent") && err.contains("trace"), "{err}");
        }

        #[test]
        fn counts_move_from_the_default() {
            assert_eq!(Verbosity::from_counts(0, 0), Verbosity::Info);
            assert_eq!(Verbosity::from_counts(1, 0), Verbosity::Debug);
            assert_eq!(Verbosity::from_counts(2, 0), Verbosity::Trace);
            assert_eq!(Verbosity::from_counts(0, 1), Verbosity::Warn);
            assert_eq!(Verbosity::from_counts(0, 2), Verbosity::Error);
            assert_eq!(Verbosity::from_counts(2, 1), Verbosity::Debug);
        }

        #[test]
        fn counts_are_clamped() {
            assert_eq!(Verbosity::from_counts(200, 0), Verbosity::Trace);
            assert_eq!(Verbosity::from_counts(0, 200), Verbosity::Silent);
        }
    }

    mod scalars {
        use super::*;

        #[test]
        fn host_accepts_ipv4_and_ipv6() {
            assert_eq!(parse_host("0.0.0.0"), Ok("0.0.0.0".parse().unwrap()));
            assert_eq!(parse_host("::1"), Ok("::1".parse().unwrap()));
        }

        #[test]
        fn host_rejects_names() {
            assert!(parse_host("localhost").is_err());
        }

        #[test]
        fn port_covers_the_whole_range() {
            assert_eq!(parse_port("0"), Ok(0));
            assert_eq!(parse_port("65535"), Ok(65535));
            assert!(parse_port("65536").is_err());
            assert!(parse_port("-1").is_err());
            assert!(parse_port("http").is_err());
        }

        #[test]
        fn formats_repo_url_drops_trailing_slashes() {
            assert_eq!(
                parse_formats_repo_url("https://github.com/org/repo/"),
                Ok("https://github.com/org/repo".into())
            );
        }

        #[test]
        fn formats_repo_url_must_be_http() {
            assert!(parse_formats_repo_url("git@github.com:org/repo").is_err());
            assert!(parse_formats_repo_url("https://").is_err());
        }

        #[test]
        fn cache_dir_must_not_be_empty() {
            assert_eq!(parse_cache_dir("/tmp/c"), Ok("/tmp/c".into()));
            assert!(parse_cache_dir(" ").is_err());
        }
    }
}
