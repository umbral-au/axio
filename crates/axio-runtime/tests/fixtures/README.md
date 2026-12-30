# Runtime test fixtures

## Ignore cases

`gitignore.txt` holds the cases that
`the_gitignore_cases_agree_with_git` in `src/files/walk/tests.rs` runs
through the file walker: a set of files and ignore files, and which
files a walk returns. Its header explains the format. Each case was
checked against Git, so the tests need no Git at run time. After
changing a case, check them all again with Git:

```sh
python3 -B gitignore.py
```

The script builds each case in a new repository in a temporary folder,
asks `git -c core.ignorecase=false check-ignore` about every listed
file, prints each disagreement and exits 1 if there is any.

## First alpha session

`alpha-1.jsonl` is a session log that the published `0.1.0-alpha.1`
wrote with scripted replies in an invented project, `/work/shop`. One
turn edits a file. The next was killed while its command ran. Never
regenerate it with a later version: it shows that later versions still
read what the first alpha left behind.
