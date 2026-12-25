# SPDX-License-Identifier: MIT
"""Runs one app: its Main.qml in a window, with `phone`, `tile` and `storage`."""
import json
import os
import subprocess
import sys
from pathlib import Path

import PySide6
from PySide6.QtCore import Property, QObject, QUrl, Signal, Slot
from PySide6.QtGui import QGuiApplication
from PySide6.QtQuick import QQuickView

from . import paths
from .telephony import Phone


class Tile(QObject):
    """The app's live tile."""
    def __init__(self, app_id, parent=None):
        super().__init__(parent)
        self.app_id, self.file = app_id, paths.TILES / f"{app_id}.json"

    @Slot(int, str, str)
    def update(self, count, title, body):
        paths.write_atomic(self.file, json.dumps(
            {"id": self.app_id, "count": count, "title": title, "body": body}, ensure_ascii=False) + "\n")

    @Slot()
    def clear(self): self.file.unlink(missing_ok=True)


class Storage(QObject):
    """Small JSON values that stay between runs."""
    def __init__(self, app_id, parent=None):
        super().__init__(parent)
        self.file = paths.APP_DATA / app_id / "storage.json"
        try:
            self.values = json.loads(self.file.read_text(encoding="utf-8"))
        except FileNotFoundError:
            self.values = {}
        except ValueError:
            os.replace(self.file, self.file.with_suffix(".bad"))  # kept, not overwritten
            self.values = {}

    @Slot(str, str, result=str)
    def get(self, key, default): return self.values.get(key, default)

    @Slot(str, str)
    def set(self, key, value):
        self.values[key] = value
        paths.write_atomic(self.file, json.dumps(self.values, ensure_ascii=False))


class System(QObject):
    """`system`: what the components need from the phone."""
    accentChanged = Signal()

    def __init__(self, parent=None):
        super().__init__(parent)
        try:
            self._accent = str(json.loads((paths.CONFIG / "azulejo" / "start.json").read_text(encoding="utf-8"))["accent"])
        except (OSError, ValueError, KeyError, TypeError):
            self._accent = "#0078D7"

    @Property(str, notify=accentChanged)
    def accent(self): return self._accent

    @Slot()
    def goHome(self):
        try:
            subprocess.Popen(["omamobile-home"])
        except OSError:
            pass


def load(app_id, folder, m, simulate, size=(480, 952)):
    """A ready QQuickView; its `problems` list holds the QML warnings."""
    if sys.platform == "win32":  # the Shapes plugin doesn't find its library by itself there
        import ctypes
        ctypes.WinDLL(os.path.join(os.path.dirname(PySide6.__file__), "Qt6QuickShapes.dll"))
    view = QQuickView()
    view.problems = []
    view.engine().warnings.connect(lambda ws: [view.problems.append(w.toString()) or print(w.toString(), file=sys.stderr) for w in ws])
    view.engine().addImportPath(str(paths.QML))
    view.objects = {"phone": Phone(simulate, view), "tile": Tile(app_id, view), "storage": Storage(app_id, view), "system": System(view)}
    for name, obj in view.objects.items():
        view.rootContext().setContextProperty(name, obj)
    view.setResizeMode(QQuickView.ResizeMode.SizeRootObjectToView)
    view.setColor("black")
    view.setTitle(m["name"] + (" (simulador)" if simulate else ""))
    view.resize(*size)
    view.setSource(QUrl.fromLocalFile(str(Path(folder) / m["main"])))
    return view


def run(m, folder, simulate):
    app = QGuiApplication([m["id"]])
    app.setApplicationName(m["name"])
    app.setDesktopFileName(m["id"])  # the window's class: one app, one window
    view = load(m["id"], folder, m, simulate)
    if view.status() != QQuickView.Status.Ready:
        for e in view.errors():
            print(e.toString(), file=sys.stderr)
        return 1
    view.show()
    return app.exec()
