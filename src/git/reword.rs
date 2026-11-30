//! Rewrite commits of the current branch without touching any file: change the message of a
//! commit (even an old one), or squash several commits in a row into one.
//!
//! The changed commit is written again, then every commit after it (up to HEAD) is written
//! again on top of it, with the same files, author and dates. Finally the branch is moved to
//! the new last commit. Since the files at HEAD are identical, this cannot conflict and leaves
//! the working folder and the index alone.

use super::command::git_bytes;
use std::collections::HashMap;
use std::path::Path;

fn text(repo: &Path, args: &[&str]) -> Result<String, String> {
    git_bytes(repo, args, None).map(|o| String::from_utf8_lossy(&o).trim().to_string())
}

/// Give `hash` the message `message`. Returns the new ID of that commit.
pub fn reword(repo: &Path, hash: &str, message: &str) -> Result<String, String> {
    rewrite_from(repo, hash, "edit commit message", |raw| {
        Ok(rebuild(raw, &HashMap::new(), Some(message)))
    })
}

/// Squash the commits from `oldest` to `newest` (a straight line: every commit after `oldest`
/// has a single parent) into one commit with `message`: the files of `newest`, the parents and
/// author of `oldest`. Returns the new commit's ID.
pub fn squash(repo: &Path, newest: &str, oldest: &str, message: &str) -> Result<String, String> {
    let oldest = text(
        repo,
        &["rev-parse", "--verify", &format!("{oldest}^{{commit}}")],
    )?;
    // Walk back from `newest` to `oldest` through single parents.
    let mut cur = text(
        repo,
        &["rev-parse", "--verify", &format!("{newest}^{{commit}}")],
    )?;
    let mut steps = 0;
    while cur != oldest {
        let raw = git_bytes(repo, &["cat-file", "commit", &cur], None)?;
        let parents = header_values(&raw, b"parent ");
        if parents.len() != 1 || steps > 10_000 {
            return Err(tr!("git.squash.not_a_line").into());
        }
        cur = parents[0].clone();
        steps += 1;
    }
    let old_raw = git_bytes(repo, &["cat-file", "commit", &oldest], None)?;
    rewrite_from(repo, newest, "squash commits", |new_raw| {
        Ok(squashed(new_raw, &old_raw, message))
    })
}

/// Write `target` again as `make(its raw object)`, then every commit between it and HEAD on
/// top of it, and move the branch. Returns the new ID of `target`.
fn rewrite_from(
    repo: &Path,
    target: &str,
    reflog: &str,
    make: impl Fn(&[u8]) -> Result<Vec<u8>, String>,
) -> Result<String, String> {
    let head = text(repo, &["rev-parse", "--verify", "HEAD"])?;
    let target = text(
        repo,
        &["rev-parse", "--verify", &format!("{target}^{{commit}}")],
    )?;
    // The branch HEAD is on, or HEAD itself when it is detached.
    let reference = text(repo, &["symbolic-ref", "-q", "HEAD"]).unwrap_or_else(|_| "HEAD".into());
    if git_bytes(repo, &["merge-base", "--is-ancestor", &target, &head], None).is_err() {
        return Err(tr!("git.reword.not_ancestor").into());
    }
    // The commits after the target, parents first.
    let after = text(
        repo,
        &[
            "rev-list",
            "--reverse",
            "--topo-order",
            "--ancestry-path",
            &format!("{target}..{head}"),
        ],
    )?;
    let store = |object: &[u8]| -> Result<String, String> {
        let new = git_bytes(
            repo,
            &["hash-object", "-t", "commit", "-w", "--stdin"],
            Some(object),
        )?;
        Ok(String::from_utf8_lossy(&new).trim().to_string())
    };

    let raw = git_bytes(repo, &["cat-file", "commit", &target], None)?;
    let new_target = store(&make(&raw)?)?;
    let mut rewritten: HashMap<String, String> = HashMap::new();
    rewritten.insert(target.clone(), new_target.clone());
    for old in after.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let raw = git_bytes(repo, &["cat-file", "commit", old], None)?;
        let new = store(&rebuild(&raw, &rewritten, None))?;
        rewritten.insert(old.to_string(), new);
    }
    let new_head = rewritten.get(&head).cloned().unwrap_or(head.clone());
    // Only if HEAD did not move meanwhile.
    git_bytes(
        repo,
        &[
            "update-ref",
            "-m",
            &format!("Git Simple GUI: {reflog}"),
            &reference,
            &new_head,
            &head,
        ],
        None,
    )?;
    Ok(new_target)
}

/// The values of the header lines starting with `key` (e.g. `parent `), in order.
fn header_values(raw: &[u8], key: &[u8]) -> Vec<String> {
    let split = raw
        .windows(2)
        .position(|w| w == b"\n\n")
        .unwrap_or(raw.len());
    raw[..split]
        .split(|&b| b == b'\n')
        .filter_map(|l| l.strip_prefix(key))
        .map(|v| String::from_utf8_lossy(v).to_string())
        .collect()
}

/// The commit replacing a squashed run: tree and committer of the newest commit, parents and
/// author of the oldest one, and the new message.
fn squashed(newest: &[u8], oldest: &[u8], message: &str) -> Vec<u8> {
    let one = |raw: &[u8], key: &[u8]| header_values(raw, key).into_iter().next();
    let mut out = String::new();
    if let Some(tree) = one(newest, b"tree ") {
        out += &format!("tree {tree}\n");
    }
    for p in header_values(oldest, b"parent ") {
        out += &format!("parent {p}\n");
    }
    if let Some(author) = one(oldest, b"author ") {
        out += &format!("author {author}\n");
    }
    if let Some(committer) = one(newest, b"committer ") {
        out += &format!("committer {committer}\n");
    }
    out += "\n";
    out += message.trim_end();
    out += "\n";
    out.into_bytes()
}

/// A commit object with its parents replaced through `map` and, when given, a new message.
/// Signatures are dropped: they would no longer match.
fn rebuild(raw: &[u8], map: &HashMap<String, String>, message: Option<&str>) -> Vec<u8> {
    let split = raw
        .windows(2)
        .position(|w| w == b"\n\n")
        .unwrap_or(raw.len());
    let (headers, body) = (&raw[..split], raw.get(split + 2..).unwrap_or(&[]));
    let mut out = Vec::with_capacity(raw.len());
    let mut skipping = false;
    for line in headers.split(|&b| b == b'\n') {
        // A line starting with a space continues the previous header (signatures, mergetag).
        if line.first() == Some(&b' ') {
            if !skipping {
                out.extend_from_slice(line);
                out.push(b'\n');
            }
            continue;
        }
        skipping = line.starts_with(b"gpgsig ")
            || line.starts_with(b"gpgsig-sha256 ")
            || (message.is_some() && line.starts_with(b"encoding "));
        if skipping {
            continue;
        }
        if let Some(parent) = line.strip_prefix(b"parent ") {
            let parent = String::from_utf8_lossy(parent).to_string();
            let parent = map.get(&parent).unwrap_or(&parent);
            out.extend_from_slice(format!("parent {parent}\n").as_bytes());
        } else {
            out.extend_from_slice(line);
            out.push(b'\n');
        }
    }
    out.push(b'\n');
    match message {
        Some(m) => {
            out.extend_from_slice(m.trim_end().as_bytes());
            out.push(b'\n');
        }
        None => out.extend_from_slice(body),
    }
    out
}

/// "Summary" and "Description" back into one commit message.
pub fn join_message(summary: &str, body: &str) -> String {
    let (summary, body) = (summary.trim(), body.trim());
    if body.is_empty() {
        summary.to_string()
    } else {
        format!("{summary}\n\n{body}")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RAW: &[u8] = b"tree 1111\nparent aaaa\nparent bbbb\nauthor A <a@x> 1 +0100\ncommitter A <a@x> 1 +0100\nencoding ISO-8859-1\ngpgsig -----BEGIN PGP SIGNATURE-----\n \n abc\n -----END PGP SIGNATURE-----\n\nOld subject\n\nOld body\n";

    #[test]
    fn keeps_everything_but_parents_message_and_signature() {
        let map = HashMap::from([("aaaa".to_string(), "cccc".to_string())]);
        let same = rebuild(RAW, &map, None);
        assert_eq!(
            String::from_utf8(same).unwrap(),
            "tree 1111\nparent cccc\nparent bbbb\nauthor A <a@x> 1 +0100\ncommitter A <a@x> 1 +0100\nencoding ISO-8859-1\n\nOld subject\n\nOld body\n"
        );
        let new = rebuild(RAW, &HashMap::new(), Some("New\n\nText\n\n"));
        assert_eq!(
            String::from_utf8(new).unwrap(),
            "tree 1111\nparent aaaa\nparent bbbb\nauthor A <a@x> 1 +0100\ncommitter A <a@x> 1 +0100\n\nNew\n\nText\n"
        );
    }

    /// A real repository: a1 - a2 - a3 (merge of side) - a4, with uncommitted changes.
    /// Rewording a2 keeps every file, the merge, the side branch and the working folder.
    #[test]
    fn rewords_an_old_commit_in_a_real_repository() {
        let dir = std::env::temp_dir().join(format!("gsg-reword-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let git = |args: &[&str]| {
            let o = crate::git::git(&dir, args);
            assert!(o.ok, "git {args:?}: {}", o.stderr);
            o.stdout.trim().to_string()
        };
        let commit = |file: &str, msg: &str| {
            std::fs::write(dir.join(file), msg).unwrap();
            git(&["add", "-A"]);
            git(&["commit", "-q", "-m", msg]);
            git(&["rev-parse", "HEAD"])
        };
        git(&["init", "-q", "-b", "main"]);
        git(&["config", "user.name", "Test"]);
        git(&["config", "user.email", "test@example.com"]);
        commit("a.txt", "a1");
        let a2 = commit("a.txt", "a2");
        git(&["checkout", "-q", "-b", "side"]);
        let side = commit("side.txt", "side");
        git(&["checkout", "-q", "main"]);
        git(&["merge", "-q", "--no-ff", "-m", "a3 merge", "side"]);
        commit("a.txt", "a4");
        std::fs::write(dir.join("a.txt"), "uncommitted").unwrap();
        let tree_before = git(&["rev-parse", "HEAD^{tree}"]);

        let new_a2 = reword(&dir, &a2, "a2 fixed\n\nwith details").unwrap();

        assert_ne!(new_a2, a2);
        assert_eq!(
            git(&["log", "-1", "--format=%B", &new_a2]),
            "a2 fixed\n\nwith details"
        );
        assert_eq!(git(&["rev-parse", "HEAD^{tree}"]), tree_before);
        assert_eq!(git(&["rev-parse", "HEAD~2"]), new_a2);
        // The merged side commit started from a2, so it is written again on the new a2; the
        // `side` branch label itself stays where it was.
        assert_ne!(git(&["rev-parse", "HEAD~1^2"]), side);
        assert_eq!(git(&["rev-parse", "HEAD~1^2^"]), new_a2);
        assert_eq!(git(&["rev-parse", "side"]), side);
        assert_eq!(git(&["symbolic-ref", "HEAD"]), "refs/heads/main");
        assert_eq!(
            git(&["log", "--topo-order", "--format=%s", "main"]),
            "a4\na3 merge\nside\na2 fixed\na1"
        );
        assert_eq!(
            std::fs::read_to_string(dir.join("a.txt")).unwrap(),
            "uncommitted"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// A real repository a1 - a2 - a3 - a4 with uncommitted changes: squashing a2 and a3
    /// gives a1 - (a2+a3) - a4 with the same files, and the working folder is untouched.
    #[test]
    fn squashes_a_run_of_commits_in_a_real_repository() {
        let dir = std::env::temp_dir().join(format!("gsg-squash-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let git = |args: &[&str]| {
            let o = crate::git::git(&dir, args);
            assert!(o.ok, "git {args:?}: {}", o.stderr);
            o.stdout.trim().to_string()
        };
        let commit = |file: &str, msg: &str| {
            std::fs::write(dir.join(file), msg).unwrap();
            git(&["add", "-A"]);
            git(&["commit", "-q", "-m", msg]);
            git(&["rev-parse", "HEAD"])
        };
        git(&["init", "-q", "-b", "main"]);
        git(&["config", "user.name", "Test"]);
        git(&["config", "user.email", "test@example.com"]);
        let a1 = commit("a.txt", "a1");
        let a2 = commit("b.txt", "a2");
        let a3 = commit("c.txt", "a3");
        commit("a.txt", "a4");
        std::fs::write(dir.join("a.txt"), "uncommitted").unwrap();
        let tree_before = git(&["rev-parse", "HEAD^{tree}"]);
        let a3_tree = git(&["rev-parse", &format!("{a3}^{{tree}}")]);

        let new = squash(&dir, &a3, &a2, "a2 and a3").unwrap();

        assert_eq!(git(&["rev-parse", "HEAD^{tree}"]), tree_before);
        assert_eq!(git(&["rev-parse", "HEAD~1"]), new);
        assert_eq!(git(&["rev-parse", "HEAD~2"]), a1);
        assert_eq!(git(&["rev-parse", &format!("{new}^{{tree}}")]), a3_tree);
        assert_eq!(git(&["log", "--format=%s", "main"]), "a4\na2 and a3\na1");
        assert_eq!(
            std::fs::read_to_string(dir.join("a.txt")).unwrap(),
            "uncommitted"
        );
        // Not a straight line (a1 is not between a3 and a4): refused.
        assert!(squash(&dir, &a1, &git(&["rev-parse", "HEAD"]), "x").is_err());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn joins_summary_and_body() {
        assert_eq!(join_message(" Fix ", ""), "Fix");
        assert_eq!(join_message("Fix", " details \n"), "Fix\n\ndetails");
    }
}
