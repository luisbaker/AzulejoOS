# SPDX-License-Identifier: MIT
"""Where things live (XDG, so the same code runs on a PC)."""
import os
from pathlib import Path

HOME = Path.home()
def _xdg(var, default): return Path(os.environ.get(var) or HOME / default)
DATA = _xdg("XDG_DATA_HOME", ".local/share")
STATE = _xdg("XDG_STATE_HOME", ".local/state")
CONFIG = _xdg("XDG_CONFIG_HOME", ".config")
APPS = DATA / "azulejo" / "apps"            # apps the user installed
APP_DATA = DATA / "azulejo" / "data"        # what they store
TILES = STATE / "azulejo" / "tiles"         # live tiles, read by the start screen
SDK = Path(__file__).resolve().parent.parent
QML = SDK / "qml"
SYSTEM_APPS = SDK.parent / "apps"           # Telefone, Mensagens, Notas


def write_atomic(path, text):
    path.parent.mkdir(parents=True, exist_ok=True)
    tmp = path.with_name(path.name + ".tmp")
    tmp.write_text(text, encoding="utf-8")
    os.replace(tmp, path)
