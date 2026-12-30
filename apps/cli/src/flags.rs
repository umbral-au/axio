//! The flags that choose a session, for `axio` and `axio ask`.

use crate::session::Choice;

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
            return Err(unsupported());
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
            return Err(unsupported());
        }
    }
    Ok((choice, model))
}
