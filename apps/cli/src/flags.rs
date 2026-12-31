//! The flags that choose a session, for `axio` and `axio ask`.

use crate::session::Choice;

/// What `command`, such as `sessions export` or nothing for `axio` itself,
/// says about the option `arg` that it does not take, or `None` when only
/// its usage helps. A key can be typed in the wrong place, so nothing else
/// of `arg` is repeated: no value, and no name that no option could have.
pub(crate) fn unknown(command: &str, arg: &str) -> Option<String> {
    let name = arg.split('=').next()?;
    let word = |text: &str| text.bytes().all(|b| b.is_ascii_lowercase() || b == b'-');
    let could_be = match name.strip_prefix("--") {
        Some(long) => (2..=24).contains(&long.len()) && word(long),
        None => name.len() == 2 && name.starts_with('-') && word(name),
    };
    if !could_be {
        return None;
    }
    let launcher = crate::launcher::name();
    let topic: Vec<&str> = command.split_whitespace().collect();
    let command = format!("{launcher} {command}").trim_end().to_owned();
    let takes = crate::help::topic(&topic)?
        .split(|c: char| !c.is_ascii_alphanumeric() && c != '-')
        .any(|documented| documented == name);
    let problem = match (takes, arg.contains('=')) {
        (true, false) => return None,
        (true, true) => format!("{name} takes no value."),
        (false, _) => format!("{command} has no option {name}."),
    };
    Some(format!("{problem} Run {command} --help for its options."))
}

/// Takes `flag` if it is a session flag, reading its value with `value`.
/// Returns whether it was one.
pub(crate) fn flag(
    choice: &mut Choice,
    flag: &str,
    value: impl FnOnce() -> Result<String, String>,
) -> Result<bool, String> {
    let chosen = match flag {
        "--continue" => Choice::Latest,
        "--session" => Choice::Open(value()?),
        "--new-session" => Choice::Named(value()?),
        _ => return Ok(false),
    };
    if *choice != Choice::New {
        return Err("Choose one of --continue, --session and --new-session.".into());
    }
    *choice = chosen;
    Ok(true)
}

/// Reads the arguments of `axio` itself, which may choose a session and,
/// with `--model`, the model.
pub(crate) fn parse(
    args: impl Iterator<Item = std::ffi::OsString>,
) -> Result<(Choice, Option<String>), String> {
    let unsupported =
        || crate::launcher::hint("Unsupported arguments. Run axio --help for usage.").into_owned();
    let mut choice = Choice::New;
    let mut model = None;
    let mut args = args;
    while let Some(arg) = args.next() {
        let arg = arg.into_string().map_err(|_| "Expected UTF-8 arguments.")?;
        let (name, mut inline) = match arg.split_once('=') {
            Some((name, value)) => (name, Some(value.to_owned())),
            None => (arg.as_str(), None),
        };
        if name == "--continue" && inline.is_some() {
            return Err(unknown("", &arg).unwrap_or_else(unsupported));
        }
        let mut value = |what: &str| match inline.take() {
            Some(value) => Ok(value),
            None => match args.next().map(std::ffi::OsString::into_string) {
                Some(Ok(value)) => Ok(value),
                Some(Err(_)) => Err("Expected UTF-8 arguments.".to_string()),
                None => Err(format!("{name} needs a {what}.")),
            },
        };
        if name == "--model" {
            if model.is_some() {
                return Err("Give --model once.".into());
            }
            model = Some(value("model id")?);
            continue;
        }
        if !flag(&mut choice, name, || value("session id"))? {
            return Err(unknown("", &arg).unwrap_or_else(unsupported));
        }
    }
    Ok((choice, model))
}
