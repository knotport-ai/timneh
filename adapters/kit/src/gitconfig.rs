//! Finding a working folder's repository and the address of its remote,
//! by reading the repository's files. No program is run.
//!
//! From the folder up, the nearest `.git` names the repository: a folder,
//! or a file holding `gitdir: <path>` (a worktree or a submodule). The
//! configuration is `config` in the repository's common folder: the folder
//! named by its `commondir` file when there is one (a worktree), else the
//! repository's folder itself. The remote is the one named `origin`, else
//! the only remote; its first `url` is the address.
//!
//! Not followed: `include` and `includeIf`, `insteadOf` rewrites, and any
//! configuration outside the repository.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

/// Configuration files larger than this are not read.
const MAX_CONFIG_BYTES: u64 = 1 << 20;
/// `.git` files and `commondir` files larger than this are not read.
const MAX_POINTER_BYTES: u64 = 4096;
/// How many folders up the search goes.
const MAX_DEPTH: usize = 128;

fn read_small(path: &Path, max: u64) -> Option<String> {
    let f = fs::File::open(path).ok()?;
    let mut text = String::new();
    f.take(max + 1).read_to_string(&mut text).ok()?;
    (text.len() as u64 <= max).then_some(text)
}

/// The configuration file of the repository `folder` is in, if any. A
/// folder that is missing or not a folder has none. The search stops at
/// the first `.git` it meets, also when that one cannot be read.
pub fn config_path(folder: &Path) -> Option<PathBuf> {
    if !folder.is_dir() {
        return None;
    }
    let mut dir = Some(folder);
    for _ in 0..MAX_DEPTH {
        let d = dir?;
        let dot = d.join(".git");
        match fs::symlink_metadata(&dot).and_then(|_| fs::metadata(&dot)) {
            Ok(md) if md.is_dir() => return common_config(&dot),
            Ok(md) if md.is_file() => {
                let text = read_small(&dot, MAX_POINTER_BYTES)?;
                let target = text
                    .lines()
                    .find_map(|l| l.trim().strip_prefix("gitdir:"))?;
                let target = target.trim();
                if target.is_empty() {
                    return None;
                }
                return common_config(&d.join(target));
            }
            Ok(_) => return None,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(_) => return None,
        }
        dir = d.parent();
    }
    None
}

/// `config` of the common folder of the repository folder `gitdir`.
fn common_config(gitdir: &Path) -> Option<PathBuf> {
    if !gitdir.is_dir() {
        return None;
    }
    let common = match read_small(&gitdir.join("commondir"), MAX_POINTER_BYTES) {
        Some(text) => {
            let rel = text.lines().next().unwrap_or("").trim();
            if rel.is_empty() {
                return None;
            }
            gitdir.join(rel)
        }
        None => gitdir.to_path_buf(),
    };
    let config = common.join("config");
    config.is_file().then_some(config)
}

/// The address of the remote of the repository `folder` is in: the first
/// `url` of the remote `origin`, else of the only remote with a `url`.
pub fn remote_url(folder: &Path) -> Option<String> {
    let text = read_small(&config_path(folder)?, MAX_CONFIG_BYTES)?;
    pick_remote(&remotes(&text))
}

fn pick_remote(remotes: &[(String, String)]) -> Option<String> {
    if let Some((_, url)) = remotes.iter().find(|(name, _)| name == "origin") {
        return Some(url.clone());
    }
    match remotes {
        [(_, url)] => Some(url.clone()),
        _ => None,
    }
}

/// Each remote with a `url`, with its first `url`, in the order met.
pub fn remotes(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut section: Option<String> = None;
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let mut line = line.to_string();
        // A value can go on over several lines, each ending in `\`.
        while line.ends_with('\\') && !line.ends_with("\\\\") {
            line.pop();
            match lines.next() {
                Some(next) => line.push_str(next),
                None => break,
            }
        }
        let t = line.trim_start();
        if t.starts_with('[') {
            section = remote_section(t);
            continue;
        }
        let Some(remote) = &section else { continue };
        let Some((key, value)) = t.split_once('=') else {
            continue;
        };
        if !key.trim().eq_ignore_ascii_case("url") {
            continue;
        }
        let Some(value) = parse_value(value) else {
            continue;
        };
        if value.is_empty() || out.iter().any(|(n, _)| n == remote) {
            continue;
        }
        out.push((remote.clone(), value));
    }
    out
}

/// The remote's name when the section header `t` opens a remote's section.
/// `[remote "name"]` keeps the name as written; the old `[remote.name]`
/// form is lower case.
fn remote_section(t: &str) -> Option<String> {
    let end = t.find(']')?;
    let inner = t[1..end].trim();
    if let Some((kind, rest)) = inner.split_once(char::is_whitespace) {
        if !kind.eq_ignore_ascii_case("remote") {
            return None;
        }
        let rest = rest.trim();
        let quoted = rest.strip_prefix('"')?.strip_suffix('"')?;
        let mut name = String::new();
        let mut chars = quoted.chars();
        while let Some(c) = chars.next() {
            if c == '\\' {
                name.extend(chars.next());
            } else {
                name.push(c);
            }
        }
        return (!name.is_empty()).then_some(name);
    }
    let (kind, name) = inner.split_once('.')?;
    (kind.eq_ignore_ascii_case("remote") && !name.is_empty()).then(|| name.to_ascii_lowercase())
}

/// A value as the configuration file writes it: quotes, escapes and a
/// comment after it.
fn parse_value(raw: &str) -> Option<String> {
    let mut out = String::new();
    let mut quoted = false;
    let mut chars = raw.trim().chars();
    // Spaces outside quotes at the end are not part of the value.
    let mut pending_space = String::new();
    while let Some(c) = chars.next() {
        match c {
            '"' => {
                out.push_str(&pending_space);
                pending_space.clear();
                quoted = !quoted;
            }
            '\\' => {
                out.push_str(&pending_space);
                pending_space.clear();
                match chars.next()? {
                    'n' => out.push('\n'),
                    't' => out.push('\t'),
                    'b' => {
                        out.pop();
                    }
                    c @ ('"' | '\\') => out.push(c),
                    _ => return None,
                }
            }
            '#' | ';' if !quoted => break,
            c if c.is_whitespace() && !quoted => pending_space.push(c),
            c => {
                out.push_str(&pending_space);
                pending_space.clear();
                out.push(c);
            }
        }
    }
    (!quoted).then_some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fresh folder for one test, inside the build's temporary folder.
    /// It holds a `.git` that is not a repository, so the search for a
    /// repository never climbs past it into the folders around it.
    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir()
            .join(format!("timneh-kit-gitconfig-{}", std::process::id()))
            .join(name);
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join(".git"), "not a repository\n").unwrap();
        dir
    }

    fn write(path: &Path, text: &str) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    const CONFIG: &str = "[core]\n\trepositoryformatversion = 0\n\tbare = false\n\
        [remote \"upstream\"]\n\turl = https://git.example.com/up/name.git\n\
        [remote \"origin\"]\n\turl = git@git.example.com:me/name.git\n\
        \tfetch = +refs/heads/*:refs/remotes/origin/*\n\
        [branch \"main\"]\n\tremote = origin\n";

    #[test]
    fn a_repository_and_a_folder_inside_it() {
        let root = scratch("plain");
        let repo = root.join("repo");
        write(&repo.join(".git/config"), CONFIG);
        fs::create_dir_all(repo.join("src/deep")).unwrap();
        assert_eq!(
            remote_url(&repo).as_deref(),
            Some("git@git.example.com:me/name.git")
        );
        assert_eq!(
            remote_url(&repo.join("src/deep")).as_deref(),
            Some("git@git.example.com:me/name.git")
        );
    }

    #[test]
    fn a_worktree_follows_gitdir_and_commondir() {
        let root = scratch("worktree");
        let main = root.join("main");
        write(&main.join(".git/config"), CONFIG);
        write(&main.join(".git/worktrees/wt/commondir"), "../..\n");
        let wt = root.join("wt");
        // Relative and absolute `gitdir` both work.
        write(&wt.join(".git"), "gitdir: ../main/.git/worktrees/wt\n");
        assert_eq!(
            remote_url(&wt).as_deref(),
            Some("git@git.example.com:me/name.git")
        );
        let abs = root.join("wt-abs");
        let target = main.join(".git/worktrees/wt");
        write(
            &abs.join(".git"),
            &format!("gitdir: {}\n", target.display()),
        );
        assert_eq!(
            remote_url(&abs).as_deref(),
            Some("git@git.example.com:me/name.git")
        );
    }

    #[test]
    fn a_submodule_has_its_own_configuration() {
        let root = scratch("submodule");
        let top = root.join("top");
        write(&top.join(".git/config"), CONFIG);
        write(
            &top.join(".git/modules/lib/config"),
            "[remote \"origin\"]\n\turl = https://git.example.com/libs/lib\n",
        );
        write(&top.join("lib/.git"), "gitdir: ../.git/modules/lib\n");
        assert_eq!(
            remote_url(&top.join("lib")).as_deref(),
            Some("https://git.example.com/libs/lib")
        );
    }

    #[test]
    fn no_repository_no_remote_or_a_missing_folder() {
        let root = scratch("none");
        fs::create_dir_all(root.join("plain")).unwrap();
        // The scratch folder's own `.git` is not a repository: nothing.
        assert_eq!(remote_url(&root.join("plain")), None);
        assert_eq!(remote_url(&root.join("missing")), None);
        let file = root.join("file.txt");
        write(&file, "x");
        assert_eq!(remote_url(&file), None);
        let bare = root.join("noremote");
        write(&bare.join(".git/config"), "[core]\n\tbare = false\n");
        assert_eq!(remote_url(&bare), None);
        let broken = root.join("broken");
        write(&broken.join(".git"), "gitdir: ../nowhere\n");
        assert_eq!(remote_url(&broken), None);
    }

    #[test]
    fn origin_else_the_only_remote() {
        let only = "[remote \"fork\"]\n\turl = https://git.example.com/fork/x\n";
        assert_eq!(
            pick_remote(&remotes(only)).as_deref(),
            Some("https://git.example.com/fork/x")
        );
        let two = "[remote \"a\"]\n\turl = https://git.example.com/a/x\n\
                   [remote \"b\"]\n\turl = https://git.example.com/b/x\n";
        assert_eq!(pick_remote(&remotes(two)), None);
        assert_eq!(
            pick_remote(&remotes(CONFIG)).as_deref(),
            Some("git@git.example.com:me/name.git")
        );
    }

    #[test]
    fn the_file_format() {
        let text = "# comment\n; comment\n\
            [Remote \"Origin\"]\n\turl = https://git.example.com/case/kept\n\
            [REMOTE \"origin\"]\n\tURL = \"https://git.example.com/a/b\" # trailing\n\
            \turl = https://git.example.com/second/url\n\
            [remote.old]\n\turl = https://git.example.com/old/form ; note\n\
            [remote \"q\\\"uote\"]\n\turl = https://git.example.com/split/\\\n\tvalue\n";
        let r = remotes(text);
        assert_eq!(
            r,
            vec![
                ("Origin".into(), "https://git.example.com/case/kept".into()),
                ("origin".into(), "https://git.example.com/a/b".into()),
                ("old".into(), "https://git.example.com/old/form".into()),
                (
                    "q\"uote".into(),
                    "https://git.example.com/split/\tvalue".into()
                ),
            ]
        );
        // The subsection is case sensitive: `Origin` is not `origin`.
        assert_eq!(
            pick_remote(&r).as_deref(),
            Some("https://git.example.com/a/b")
        );
        assert_eq!(parse_value(" \"open"), None);
        assert_eq!(parse_value(" a\\x"), None);
    }
}
