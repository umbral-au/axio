//! Which remote a branch goes to, and which repository that is. An address
//! can hold a password, so only its parts leave this file.
use super::run::{Keep, Stop, Tools, run};
use super::{Trouble, visible_name};
use crate::changes::TIME;
use std::path::Path;
use std::process::Command;

const MANY: &str =
    "This remote has several addresses. Push in a terminal, so you see each place it goes to.";
pub(super) const SPLIT: &str = "This remote reads from one repository and pushes to another. Push in a terminal, or give it one address with git remote set-url.";
pub(super) const MIRROR: &str =
    "This remote is a mirror, so a push would replace all of it. Axio leaves it.";
const UNREAD: &str = "Git could not read this repository’s remotes.";
const NONE: &str = "This repository has no remote. Add its GitHub address with git remote add.";
pub(super) const ODD: &str = "Git is set to push this branch to something that is no remote of this repository, or has a name Axio can’t pass on safely. Check it with git remote and git config.";
pub(super) const FOREIGN: &str =
    "This remote has no https or SSH address of a repository on GitHub, so gh can’t use it.";

#[derive(Clone, Debug)]
pub struct Repository {
    pub host: String,
    pub owner: String,
    pub name: String,
    // Behind another port there can be another server. None for the usual one.
    port: Option<u16>,
}

// GitHub takes names in any case.
impl PartialEq for Repository {
    fn eq(&self, other: &Self) -> bool {
        (&self.host, self.port) == (&other.host, other.port)
            && self.owner.eq_ignore_ascii_case(&other.owner)
            && self.name.eq_ignore_ascii_case(&other.name)
    }
}
impl Eq for Repository {}

fn plain(text: &str) -> bool {
    !text.is_empty()
        && !text.starts_with(['-', '.'])
        && text
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
}

impl Repository {
    /// The owner and name as GitHub writes them together.
    pub fn named(host: &str, full: &str) -> Option<Self> {
        let (owner, name) = full.split_once('/')?;
        let known = |s: &str| s.len() <= 100 && plain(s);
        // A repository may start with a dot, as `.github` does.
        (known(owner) && known(name.strip_prefix('.').unwrap_or(name))).then(|| Self {
            host: host.into(),
            owner: owner.into(),
            name: name.into(),
            port: None,
        })
    }

    pub fn full(&self) -> String {
        format!("{}/{}", self.owner, self.name)
    }

    pub(super) fn parse(address: &str) -> Option<Self> {
        if address.contains(char::is_control) {
            return None;
        }
        let lower = address.to_ascii_lowercase();
        let (authority, path) = if lower.starts_with("https://") || lower.starts_with("ssh://") {
            address.split_once("://")?.1.split_once('/')?
        } else if address.contains("://") {
            return None;
        } else {
            // The short SSH form, where the first colon ends the host.
            let (host, path) = address.split_once(':')?;
            (!host.contains('/')).then_some((host, path))?
        };
        // Git, SSH and a browser can each find another server in an address
        // with odd signs before the last @, so any of them is refused.
        let host = match authority.split_once('@') {
            Some((login, host)) => {
                let https = lower.starts_with("https://");
                let (name, word) = match login.split_once(':') {
                    Some((name, word)) if https => (name, word),
                    _ => (login, "x"),
                };
                (plain(name) && plain(word)).then_some(host)?
            }
            None => authority,
        };
        let host = host.to_ascii_lowercase();
        let usual = if lower.starts_with("https://") {
            443
        } else {
            22
        };
        let (host, port) = match host.split_once(':') {
            Some((host, port)) => (host, port.parse().ok()?),
            None => (host.as_str(), usual),
        };
        // GitHub answers SSH there as well, for networks that block it.
        let (host, port) = match (host, port) {
            ("ssh.github.com", 22 | 443) => ("github.com", None),
            ("www.github.com", port) if port == usual => ("github.com", None),
            (host, port) => (host, (port != usual).then_some(port)),
        };
        if port.is_some() && usual == 443 {
            return None;
        }
        let known = host.len() <= 253 && plain(host) && !host.contains('_');
        let path = path.trim_matches('/');
        let found = Self::named(host, path.strip_suffix(".git").unwrap_or(path));
        found.filter(|_| known).map(|found| Self { port, ..found })
    }
}

pub(super) struct Remote {
    pub name: String,
    /// Stands for both addresses, so that a change of either shows.
    pub print: String,
    pub repository: Repository,
    // Where a push goes. It can hold a password.
    address: String,
}

impl Remote {
    /// Lists what the place that gets a push has, by the names in `args`.
    /// Other programs can read a command line, so the address isn’t on it. A
    /// made-up one stands there, which Git turns into the real one just once.
    pub fn list(&self, tools: &Tools, root: &Path, args: &[String]) -> Command {
        const STANDS: &str = "axio-push::there";
        let mut cmd = tools.git(root);
        cmd.env("GIT_CONFIG_COUNT", "1")
            .env(
                "GIT_CONFIG_KEY_0",
                format!("url.{}.insteadOf", self.address),
            )
            .env("GIT_CONFIG_VALUE_0", STANDS)
            .args(["ls-remote", "--refs", "--", STANDS])
            .args(args);
        cmd
    }
}

/// The remote a push of `branch` goes to, as Git itself would choose it.
pub(super) fn choose(
    tools: &Tools,
    root: &Path,
    branch: &str,
    wanted: Option<&str>,
) -> Result<Remote, Trouble> {
    let ask = |args: &[&str]| local(tools, root, args);
    let names = ask(&["remote"])?.unwrap_or_default();
    let names: Vec<&str> = names.lines().filter(|n| !n.is_empty()).collect();
    if names.is_empty() {
        return Err(NONE.into());
    }
    let mut found = wanted.map(str::to_owned);
    for key in [
        format!("branch.{branch}.pushRemote"),
        "remote.pushDefault".into(),
        format!("branch.{branch}.remote"),
    ] {
        if found.is_none() {
            // A dot stands for this repository itself.
            found = ask(&["config", "--get", &key])?.filter(|name| name != ".");
        }
    }
    let name = match found {
        Some(name) => name,
        None if names.contains(&"origin") => "origin".into(),
        None if names.len() == 1 => names[0].into(),
        None => {
            let plain = names.into_iter().filter(|n| safe(n)).take(20);
            return Err(Trouble::Which(plain.map(Into::into).collect()));
        }
    };
    if !names.contains(&name.as_str()) || !safe(&name) {
        return Err(ODD.into());
    }
    let mirror = format!("remote.{name}.mirror");
    if ask(&["config", "--type=bool", "--get", &mirror])?.as_deref() == Some("true") {
        return Err(MIRROR.into());
    }
    // Git asks one address what is there and pushes to the other.
    let address = |which: &[&str]| {
        let args = [&["remote", "get-url", "--all"], which, &["--", &name]].concat();
        let address = ask(&args)?.ok_or(UNREAD)?;
        if address.lines().count() != 1 {
            return Err(Trouble::from(MANY));
        }
        let repository = Repository::parse(&address).ok_or(FOREIGN)?;
        Ok((address, repository))
    };
    let (from, source) = address(&[])?;
    let (to, repository) = address(&["--push"])?;
    if source != repository {
        return Err(SPLIT.into());
    }
    Ok(Remote {
        print: axio_files::digest::fingerprint(format!("{from}\n{to}").as_bytes()),
        name,
        repository,
        address: to,
    })
}

// It stands in commands, and Git would expand a pattern.
fn safe(name: &str) -> bool {
    visible_name(name) && !name.contains(['*', '?', '['])
}

/// A question to the local repository. None when Git has no such setting.
pub(super) fn local(tools: &Tools, root: &Path, args: &[&str]) -> Result<Option<String>, Trouble> {
    let mut cmd = tools.git(root);
    cmd.args(args);
    let done = run(cmd, None, Keep::First(64 * 1024), TIME, &Stop::default())
        .map_err(|_| Trouble::from(UNREAD))?;
    match done.code {
        Some(0) => {
            let text = String::from_utf8(done.out).map_err(|_| UNREAD)?;
            // Git ends its answer with one line break. Any other is part of it.
            Ok(Some(text.strip_suffix('\n').unwrap_or(&text).to_owned()))
        }
        Some(1) => Ok(None),
        _ => Err(UNREAD.into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn https_and_ssh_addresses_name_the_same_repository() {
        let expected = Repository::named("github.com", "example/project").unwrap();
        for address in [
            "https://github.com/example/project",
            "https://github.com/example/project.git",
            "https://github.com/example/project/",
            "HTTPS://GitHub.com/Example/Project.git",
            "https://www.github.com/example/project",
            "https://name@github.com:443/example/project.git",
            "https://name:hunter2@github.com/example/project.git",
            "git@github.com:example/project.git",
            "github.com:example/project",
            "ssh://git@github.com/example/project.git",
            "ssh://git@ssh.github.com:443/example/project.git",
        ] {
            assert_eq!(
                Repository::parse(address),
                Some(expected.clone()),
                "{address}"
            );
        }
        let own = Repository::parse("git@code.example.org:deep-sea/.github.git").unwrap();
        assert_eq!(
            (own.host.as_str(), own.full()),
            ("code.example.org", "deep-sea/.github".into())
        );
    }

    #[test]
    fn another_port_is_another_place() {
        let parse = |address: &str| Repository::parse(address).unwrap();
        let plain = parse("git@code.example:deep/sea.git");
        assert_eq!(plain, parse("ssh://git@code.example:22/deep/sea.git"));
        assert_eq!(plain, parse("https://code.example:443/deep/sea.git"));
        let other = parse("ssh://git@code.example:2222/deep/sea.git");
        assert_ne!(plain, other);
        assert_ne!(other, parse("ssh://git@code.example:2223/deep/sea.git"));
        assert_eq!(other.host, "code.example");
    }

    #[test]
    fn anything_else_is_not_a_repository_on_github() {
        for address in [
            "",
            "/srv/project.git",
            "../project",
            "C:\\work\\project",
            "file:///srv/project.git",
            "http://github.com/example/project",
            "git://github.com/example/project",
            "ext::sh -c touch% /tmp/x",
            "https://github.com/project",
            "https://github.com/a/b/c",
            "https://github.com:8443/example/project",
            "https://-host/example/project",
            "https://github.com/--repo/project",
            "https://github.com/example/pro ject",
            "https://github.com/example/..",
            "git@host name:example/project",
            // Programs disagree on where the server's name begins in these.
            "https://evil.example?@github.com/example/project",
            "https://evil.example#@github.com/example/project",
            "https://evil.example\\@github.com/example/project",
            "https://evil.example%2f@github.com/example/project",
            "https://name@evil.example@github.com/example/project",
            "https://@github.com/example/project",
            "https://:word@github.com/example/project",
            "https://github.com\n/example/project",
            "https://github.com/example/project\n",
            "git@github.com:example/project.git\r",
            "ssh://git@github.com:22443443/example/project",
            "ssh://-oProxyCommand=x@github.com/example/project",
            "ssh://git@evil.example@github.com/example/project",
            "ssh://git:word@github.com/example/project",
            "git@evil.example@github.com:example/project",
            "-oProxyCommand=x@github.com:example/project",
            "-git@github.com:example/project",
            "git\u{1b}@github.com:example/project",
            "a b@github.com:example/project",
            "@github.com:example/project",
            "evil.example?@github.com:example/project",
        ] {
            assert_eq!(Repository::parse(address), None, "{address}");
        }
    }
}
