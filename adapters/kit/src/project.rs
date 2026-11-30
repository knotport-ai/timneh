//! The project a thread belongs to: the address of the repository the work
//! is in, written one way on every machine.
//!
//! The normal form is `host/path`, all lower case: the host name without
//! scheme, user, password or port, then the repository's path on that host
//! (one segment or more, nested groups included) without a leading or
//! trailing `/` and without a trailing `.git`. The node writes projects by
//! the same rules, so both give the same answer for every address.
//!
//! [`normal_project`] writes an address in the normal form; [`Projects`]
//! finds the project of a working folder from its repository's
//! configuration (see [`crate::gitconfig`]) and remembers it for a while.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant};

use crate::gitconfig;

/// The longest project, in characters.
pub const MAX_PROJECT_CHARS: usize = 300;

/// The URL schemes read.
const SCHEMES: &[&str] = &["https", "http", "ssh", "git", "git+ssh", "ssh+git"];

/// The normal form of a repository address, or `None` when `text` is not
/// the address of a repository on a network host.
///
/// Read: an address with the scheme `https`, `http`, `ssh`, `git`,
/// `git+ssh` or `ssh+git`, with or without credentials and port;
/// `[user@]host:path`, the form of a secure shell address; and `host/path`,
/// the normal form itself, so writing a project again gives the same
/// project. The host is a name of letters, digits and hyphens with at least
/// one dot: a single word, such as a drive letter or a local alias, is not
/// a network host. A path segment is letters, digits and `. _ ~ % + -`,
/// never `.` or `..`; repeated slashes count as one. White space, control
/// characters, `\`, `?` or `#` anywhere, or letters outside ASCII: none.
/// At most 300 characters.
pub fn normal_project(text: &str) -> Option<String> {
    let v = text.trim_matches(' ').to_ascii_lowercase();
    if v.is_empty()
        || v.chars().any(|c| {
            c.is_ascii_whitespace()
                || c == '\u{b}'
                || c.is_control()
                || matches!(c, '\\' | '?' | '#')
        })
    {
        return None;
    }
    let (host, path) = if has_scheme(&v) {
        scheme_parts(&v)?
    } else if v.split('/').next().is_some_and(|first| first.contains(':')) {
        short_parts(&v)?
    } else {
        // host/path
        let (host, path) = v.split_once('/')?;
        if host.is_empty() || host.contains('@') {
            return None;
        }
        (host, path)
    };
    if host.len() > 253 || !host_ok(host) {
        return None;
    }
    let path = normal_path(path)?;
    let out = format!("{host}/{path}");
    (out.chars().count() <= MAX_PROJECT_CHARS).then_some(out)
}

/// `^[a-z][a-z0-9+.-]*://`
fn has_scheme(v: &str) -> bool {
    let Some((scheme, _)) = v.split_once("://") else {
        return false;
    };
    let mut b = scheme.bytes();
    b.next().is_some_and(|c| c.is_ascii_lowercase())
        && b.all(|c| {
            c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, b'+' | b'.' | b'-')
        })
}

/// `scheme://[userinfo@]host[:port][/path]`; the userinfo ends at the last
/// `@` before the first `/`.
fn scheme_parts(v: &str) -> Option<(&str, &str)> {
    let (scheme, rest) = v.split_once("://")?;
    if !SCHEMES.contains(&scheme) {
        return None;
    }
    let (authority, path) = match rest.find('/') {
        Some(i) => (&rest[..i], &rest[i..]),
        None => (rest, ""),
    };
    let hostport = match authority.rfind('@') {
        Some(i) => &authority[i + 1..],
        None => authority,
    };
    let host = match hostport.split_once(':') {
        Some((h, port))
            if (1..=5).contains(&port.len()) && port.bytes().all(|b| b.is_ascii_digit()) =>
        {
            h
        }
        Some(_) => return None,
        None => hostport,
    };
    (!host.is_empty()).then_some((host, path))
}

/// `[user@]host:path`, when a `:` comes before any `/`.
fn short_parts(v: &str) -> Option<(&str, &str)> {
    let (prefix, path) = v.split_once(':')?;
    let host = match prefix.split_once('@') {
        Some((user, host)) if !user.is_empty() && !host.contains('@') => host,
        Some(_) => return None,
        None => prefix,
    };
    (!host.is_empty()).then_some((host, path))
}

/// Labels of letters, digits and hyphens, not starting or ending with a
/// hyphen; at least two of them.
fn host_ok(host: &str) -> bool {
    let labels: Vec<&str> = host.split('.').collect();
    labels.len() >= 2
        && labels.iter().all(|l| {
            !l.is_empty()
                && !l.starts_with('-')
                && !l.ends_with('-')
                && l.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        })
}

fn normal_path(path: &str) -> Option<String> {
    let joined = path
        .split('/')
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>()
        .join("/");
    let stem = joined.strip_suffix(".git").unwrap_or(&joined);
    let stem = stem.trim_matches('/');
    let ok = !stem.is_empty()
        && stem.split('/').all(|seg| {
            !seg.is_empty()
                && seg != "."
                && seg != ".."
                && seg.bytes().all(|b| {
                    b.is_ascii_lowercase()
                        || b.is_ascii_digit()
                        || matches!(b, b'.' | b'_' | b'~' | b'%' | b'+' | b'-')
                })
        });
    ok.then(|| stem.to_string())
}

/// How long a folder's project is remembered before it is looked up again.
const REMEMBER: Duration = Duration::from_secs(60);

/// Finds the project of working folders and remembers each for a minute,
/// so a call that meets the same folder many times reads its repository's
/// configuration once.
#[derive(Default)]
pub struct Projects {
    known: RefCell<HashMap<String, (Instant, Option<String>)>>,
}

impl Projects {
    pub fn new() -> Self {
        Projects::default()
    }

    /// The project of the repository `folder` is in, read from that
    /// repository's configuration without running any program. A folder
    /// that is missing, unreadable or not in a repository with a network
    /// remote has none.
    pub fn of_folder(&self, folder: &str) -> Option<String> {
        if let Some((at, p)) = self.known.borrow().get(folder)
            && at.elapsed() < REMEMBER
        {
            return p.clone();
        }
        let p = gitconfig::remote_url(Path::new(folder)).and_then(|u| normal_project(&u));
        let mut known = self.known.borrow_mut();
        if known.len() > 10_000 {
            known.clear();
        }
        known.insert(folder.to_string(), (Instant::now(), p.clone()));
        p
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The node's table of addresses and their normal forms (its test of
    /// `core.normal_project`), with the same answers.
    const CASES: &[(&str, Option<&str>)] = &[
        (
            "https://git.example.com/Owner/Name.git",
            Some("git.example.com/owner/name"),
        ),
        (
            "git@git.example.com:owner/name",
            Some("git.example.com/owner/name"),
        ),
        (
            "ssh://git@git.example.com:22/owner/name/",
            Some("git.example.com/owner/name"),
        ),
        (
            "https://user:token@git.example.com/owner/name",
            Some("git.example.com/owner/name"),
        ),
        (
            "https://user:p:a@ss@git.example.com/owner/name",
            Some("git.example.com/owner/name"),
        ),
        (
            "http://git.example.com/owner/name",
            Some("git.example.com/owner/name"),
        ),
        (
            "git://git.example.com/owner/name.git",
            Some("git.example.com/owner/name"),
        ),
        (
            "git+ssh://git@git.example.com/owner/name",
            Some("git.example.com/owner/name"),
        ),
        (
            "ssh+git://git.example.com/owner/name",
            Some("git.example.com/owner/name"),
        ),
        (
            "https://git.example.com:8443/owner/name",
            Some("git.example.com/owner/name"),
        ),
        (
            "git@git.example.com:/owner/name.git",
            Some("git.example.com/owner/name"),
        ),
        (
            "git.example.com:owner/name",
            Some("git.example.com/owner/name"),
        ),
        (
            "  git@git.example.com:owner/name.git  ",
            Some("git.example.com/owner/name"),
        ),
        (
            "https://git.example.com/owner/name///",
            Some("git.example.com/owner/name"),
        ),
        (
            "https://git.example.com/owner/name.git/",
            Some("git.example.com/owner/name"),
        ),
        (
            "https://git.example.com//owner//name",
            Some("git.example.com/owner/name"),
        ),
        (
            "HTTPS://Git.Example.COM/OWNER/Name.GIT",
            Some("git.example.com/owner/name"),
        ),
        (
            "https://code.example.org/group/sub/team/name.git",
            Some("code.example.org/group/sub/team/name"),
        ),
        (
            "git@code.example.org:group/sub/name",
            Some("code.example.org/group/sub/name"),
        ),
        (
            "https://code.example.org/solo.git",
            Some("code.example.org/solo"),
        ),
        (
            "https://git.example.com/o.w-n_e~r/n%2ba+me",
            Some("git.example.com/o.w-n_e~r/n%2ba+me"),
        ),
        (
            "git.example.com/owner/name",
            Some("git.example.com/owner/name"),
        ),
        (
            "git.example.com/Owner/Name.git",
            Some("git.example.com/owner/name"),
        ),
        // Not a network repository.
        ("/work/repo", None),
        ("/work/repo.git", None),
        ("./repo", None),
        ("repo", None),
        ("src/app", None),
        ("~/code/repo", None),
        ("file:///work/repo", None),
        ("file://git.example.com/owner/name", None),
        ("ftp://git.example.com/owner/name", None),
        ("C:\\work\\repo", None),
        ("c:/work/repo", None),
        ("git@gitbox:owner/name", None),
        ("ssh://localhost/owner/name", None),
        ("https://git.example.com", None),
        ("https://git.example.com/", None),
        ("https://git.example.com/.git", None),
        ("https://git.example.com/owner/../name", None),
        ("https://git.example.com/owner/./name", None),
        ("https://git.example.com/owner/name?tab=readme", None),
        ("https://git.example.com/owner/name#top", None),
        ("https://git.example.com:abc/owner/name", None),
        ("https://git.example.com:/owner/name", None),
        ("https://[::1]/owner/name", None),
        ("https://-bad.example.com/owner/name", None),
        ("https://git.example.com/own er/name", None),
        ("https://git.example.com/owner/na\tme", None),
        ("https://git.example.com/own\u{e9}r/name", None),
        ("", None),
        ("   ", None),
    ];

    #[test]
    fn the_nodes_table() {
        let wrong: Vec<String> = CASES
            .iter()
            .filter(|(a, want)| normal_project(a).as_deref() != *want)
            .map(|(a, want)| format!("{a:?} gives {:?}, want {want:?}", normal_project(a)))
            .collect();
        assert!(wrong.is_empty(), "{}", wrong.join("; "));
        for (a, want) in CASES {
            if let Some(w) = want {
                assert_eq!(normal_project(w).as_deref(), Some(*w), "{a}: idempotent");
            }
        }
    }

    #[test]
    fn the_limit() {
        let ok = format!("git.example.com/{}", "a".repeat(284));
        assert_eq!(normal_project(&ok), Some(ok.clone()));
        let long = format!("https://git.example.com/{}.git", "a".repeat(285));
        assert_eq!(normal_project(&long), None);
        // Only the normal form counts, not the credentials.
        let creds = format!("https://{}@git.example.com/owner/name", "t".repeat(400));
        assert_eq!(
            normal_project(&creds).as_deref(),
            Some("git.example.com/owner/name")
        );
    }

    #[test]
    fn more_cases() {
        for (a, want) in [
            (
                "ssh://git@git.example.com/owner/name.git",
                Some("git.example.com/owner/name"),
            ),
            (
                "ssh://git.example.com/owner/name",
                Some("git.example.com/owner/name"),
            ),
            (
                "ssh://git@git.example.com:2222/team/other.git",
                Some("git.example.com/team/other"),
            ),
            (
                "git@git.example.com:Team/Alpha.git",
                Some("git.example.com/team/alpha"),
            ),
            (
                "https://git.example.com/a.git/b",
                Some("git.example.com/a.git/b"),
            ),
            (
                "https://git.example.com/a/b.git.git",
                Some("git.example.com/a/b.git"),
            ),
            (
                "https://git.example.com/a/b.github",
                Some("git.example.com/a/b.github"),
            ),
            ("user:secret@git.example.com:a/b", None),
            ("git@:a/b", None),
            ("@git.example.com:a/b", None),
            ("git.example.com.:a/b", None),
            ("git_x.example.com/a/b", None),
            ("FILE://localhost/work/repo", None),
            ("\\\\server\\share\\repo", None),
            ("https://git.example.com/a\u{0}/b", None),
        ] {
            assert_eq!(normal_project(a).as_deref(), want, "{a:?}");
        }
        let creds = normal_project("https://user:secret@git.example.com/a/b").unwrap();
        assert!(!creds.contains("secret"));
    }
}
