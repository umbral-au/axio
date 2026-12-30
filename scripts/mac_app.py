"""Pack the release's Mac app, and check the copy a person would unpack."""
from pathlib import Path
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
sys.path.append(str(ROOT / "apps/desktop"))
import notices  # noqa: E402
import package  # noqa: E402

# Its own name and identity, so it never replaces an earlier Axio.app.
NAME = "Axio Alpha"
APP = f"{NAME}.app"
PROGRAM = "Contents/MacOS/Axio"
ENGINE = "Contents/Helpers/axio"
NOTICES = f"Contents/Resources/{notices.NAME}"
# The app keeps its licences when somebody moves it out of the folder.
# The last two are for what dictation adds, which no package lists.
PARTS = ("Contents/Info.plist", "Contents/Resources/LICENSE", NOTICES,
         "Contents/Resources/Speech licences.txt", "Contents/Resources/Spelling list.txt")
README = """{name} {version}

Move {name}.app to your Applications folder, then open it. It needs a
Mac with Apple silicon and macOS 15 or later. It replaces no earlier Axio.

The matching axio command is inside, and the app uses that copy. Settings and
chats stay in Axio's usual folders, ~/.config/axio and ~/.local/share/axio.
To remove the app, first remove the keys it saved, then delete it:
https://github.com/umbral-au/axio#update-go-back-or-remove
Your settings and chats stay.

THIRD-PARTY-NOTICES.txt has the licences of the open-source software inside.

Commit: {commit}
"""


def pack(app, archive, version, commit):
    files = {}
    for path in sorted(app.rglob("*")):
        if path.is_symlink():
            raise ValueError(f"Expected a file but found a link: {path.name}")
        if path.is_file():
            name = path.relative_to(app).as_posix()
            mode = 0o755 if name in (PROGRAM, ENGINE) else 0o644
            files[f"{NAME}/{APP}/{name}"] = (path.read_bytes(), mode)
    for name in (PROGRAM, ENGINE, *PARTS):
        if f"{NAME}/{APP}/{name}" not in files:
            raise ValueError(f"The Mac app has no {name}.")
    files[f"{NAME}/LICENSE"] = ((ROOT / "LICENSE").read_bytes(), 0o644)
    files[f"{NAME}/{notices.NAME}"] = files[f"{NAME}/{APP}/{NOTICES}"]
    text = README.format(name=NAME, version=version, commit=commit)
    files[f"{NAME}/README.txt"] = (text.encode(), 0o644)
    package.write(archive, files)


def unpack(archive, folder):
    """The unpacked app, from an archive that holds only the app's own folder."""
    package.unpack(archive, folder)
    top = folder / NAME
    if [p.name for p in folder.iterdir()] != [NAME] or \
            {p.name for p in top.iterdir()} != {APP, "LICENSE", "README.txt", notices.NAME}:
        raise ValueError("unexpected archive contents")
    return top / APP


def check(app, version, launch=False):
    """Run the app's own axio, and open the app if asked, with private state."""
    with tempfile.TemporaryDirectory(prefix="axio-app.") as temp:
        env = package.private_state(Path(temp).resolve() / "data", "macos")
        if package.helper_version(app / ENGINE, env) != version:
            raise ValueError("The app holds another version of axio.")
        if launch:
            package.check_launch(app / PROGRAM, "macos", env)
