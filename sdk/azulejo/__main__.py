# SPDX-License-Identifier: MIT
"""azulejo: make, try, package and install apps.

  azulejo new FOLDER ID [NAME]   a new app from the template
  azulejo check FOLDER           look for problems in its azulejo.json
  azulejo run APP [--sim]        run a folder or an installed app; --sim
                                 pretends to have a modem (always so on a PC)
  azulejo package FOLDER         make ID-VERSION.azl
  azulejo install FILE.azl       install it (or a folder) for this user
  azulejo remove ID              uninstall it; what it stored is kept
  azulejo list                   installed apps

An app runs as you, with no sandbox: install only what you trust.
"""
import json
import shutil
import sys
from pathlib import Path

from . import packages, paths


def main(argv):
    if not argv or argv[0] in ("-h", "--help", "help"):
        print(__doc__.strip())
        return 0
    cmd, args = argv[0], [a for a in argv[1:] if a != "--sim"]
    need = {"new": 2, "check": 1, "run": 1, "package": 1, "install": 1, "remove": 1, "list": 0}
    if cmd not in need or len(args) < need[cmd]:
        print(__doc__.strip(), file=sys.stderr)
        return 2
    try:
        if cmd == "new":
            folder, app_id = Path(args[0]), args[1]
            if not packages.ID.fullmatch(app_id):
                raise packages.Invalid('ID: lower-case words with dots, such as "pt.exemplo.notas"')
            if folder.exists():
                raise packages.Invalid(f"{folder} already exists")
            shutil.copytree(paths.SDK / "template", folder)
            name = args[2] if len(args) > 2 else app_id.rsplit(".", 1)[-1].capitalize()
            paths.write_atomic(folder / "azulejo.json", json.dumps(
                {"id": app_id, "name": name, "version": "0.1.0", "main": "Main.qml", "icon": "icon.svg"}, indent=2, ensure_ascii=False) + "\n")
            packages.manifest(folder)
            print(f"{folder}: azulejo run {folder}")
        elif cmd == "check":
            print("ok:", packages.manifest(args[0])["id"])
        elif cmd == "run":
            from . import runner
            m, folder = packages.find(args[0])
            return runner.run(m, folder, "--sim" in argv or not sys.platform.startswith("linux"))
        elif cmd == "package":
            print(packages.package(args[0]))
        elif cmd == "install":
            m = packages.install(args[0])
            print(f"installed {m['name']} {m['version']}")
        elif cmd == "remove":
            packages.remove(args[0])
            print("removed", args[0])
        elif cmd == "list":
            for app_id, (m, folder) in packages.installed().items():
                print(f"{app_id}\t{m['version']}\t{m['name']}\t{folder}")
    except (packages.Invalid, OSError) as e:
        print(f"azulejo: {e}", file=sys.stderr)
        return 1
    return 0


sys.exit(main(sys.argv[1:]))
