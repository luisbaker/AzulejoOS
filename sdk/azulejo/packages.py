# SPDX-License-Identifier: MIT
"""App folders and .azl packages (a zip of the folder, like a .xap was)."""
import json
import re
import shutil
import tempfile
import zipfile
from pathlib import Path, PurePosixPath

from . import paths

ID = re.compile(r"[a-z][a-z0-9]*(\.[a-z][a-z0-9_]*)+")
MAX_FILES, MAX_BYTES = 2000, 200 * 1024 * 1024


class Invalid(Exception):
    pass


def manifest(folder):
    """The app's azulejo.json, checked. Raises Invalid with every problem."""
    folder = Path(folder)
    try:
        m = json.loads((folder / "azulejo.json").read_text(encoding="utf-8"))
    except (OSError, ValueError) as e:
        raise Invalid(f"azulejo.json: {e}")
    if not isinstance(m, dict):
        raise Invalid("azulejo.json: not an object")
    bad = []
    if not ID.fullmatch(str(m.get("id", ""))):
        bad.append('id: lower-case words with dots, such as "pt.exemplo.notas"')
    for key in ("name", "version"):
        # One line: both go into a desktop entry.
        if not isinstance(m.get(key), str) or not m[key].strip() or not m[key].isprintable():
            bad.append(f"{key}: missing, or not one line of text")
    for key, default in (("main", "Main.qml"), ("icon", "icon.svg")):
        rel = m.setdefault(key, default)
        if not isinstance(rel, str) or not safe(rel) or not (folder / rel).is_file():
            bad.append(f"{key}: no such file in the app: {rel}")
    if bad:
        raise Invalid("\n".join(bad))
    return m


def safe(name):
    p = PurePosixPath(name)
    return bool(name) and "\\" not in name and ":" not in name and not p.is_absolute() and ".." not in p.parts


def package(folder, out=None):
    folder = Path(folder).resolve()
    m = manifest(folder)
    out = Path(out or f"{m['id']}-{m['version']}.azl").resolve()
    with zipfile.ZipFile(out, "w", zipfile.ZIP_DEFLATED) as z:
        for f in sorted(folder.rglob("*")):
            rel = f.relative_to(folder)
            hidden = any(p.startswith(".") or p == "__pycache__" for p in rel.parts)
            if f.is_file() and not f.is_symlink() and not hidden and f != out and f.suffix != ".azl":
                z.write(f, rel.as_posix())
    return out


def unpack(azl, dest):
    with zipfile.ZipFile(azl) as z:
        infos = z.infolist()
        if len(infos) > MAX_FILES or sum(i.file_size for i in infos) > MAX_BYTES:
            raise Invalid("the package is too big")
        for i in infos:
            if not safe(i.filename) or (i.external_attr >> 16) & 0o170000 == 0o120000:
                raise Invalid(f"unsafe path in the package: {i.filename}")
        z.extractall(dest)


def desktop_entry(m, folder, command="azulejo"):
    name = m["name"].strip().replace("\\", "\\\\")
    return ("[Desktop Entry]\nType=Application\n"
            f"Name={name}\nExec={command} run {m['id']}\nIcon={(Path(folder) / m['icon']).as_posix()}\n"
            f"StartupWMClass={m['id']}\nTerminal=false\nCategories=Utility;\n")


def install(source):
    """Install a .azl or an app folder for this user. Returns its manifest."""
    source = Path(source)
    paths.APPS.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=paths.APPS, prefix=".new-") as tmp:
        new = Path(tmp) / "app"
        if source.is_dir():
            manifest(source)
            shutil.copytree(source, new, ignore=shutil.ignore_patterns(".*", "__pycache__", "*.azl"))
        else:
            try:
                unpack(source, new)
            except (OSError, zipfile.BadZipFile) as e:
                raise Invalid(f"{source}: {e}")
        m = manifest(new)
        dest = paths.APPS / m["id"]
        old = Path(tmp) / "old"
        if dest.exists():
            dest.rename(old)
        try:
            new.rename(dest)
        except OSError:
            if old.exists():
                old.rename(dest)
            raise
    paths.write_atomic(paths.DATA / "applications" / f"{m['id']}.desktop", desktop_entry(m, dest))
    return m


def remove(app_id):
    if not ID.fullmatch(app_id) or not (paths.APPS / app_id).is_dir():
        raise Invalid(f"not installed: {app_id}")
    shutil.rmtree(paths.APPS / app_id)
    (paths.DATA / "applications" / f"{app_id}.desktop").unlink(missing_ok=True)
    (paths.TILES / f"{app_id}.json").unlink(missing_ok=True)


def installed():
    found = {}
    for base in (paths.SYSTEM_APPS, paths.APPS):
        for f in sorted(base.glob("*/azulejo.json")) if base.is_dir() else []:
            try:
                m = manifest(f.parent)
            except Invalid:
                continue
            found[m["id"]] = (m, f.parent)
    return found


def find(ref):
    """An app by folder or by id."""
    if (Path(ref) / "azulejo.json").is_file():
        return manifest(ref), Path(ref).resolve()
    if ref in (apps := installed()):
        return apps[ref]
    raise Invalid(f"no such app: {ref}")
