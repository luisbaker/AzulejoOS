# SPDX-License-Identifier: MIT
"""The interface on a PC.  python preview.py [--test OUTDIR]"""
import os, sys
from pathlib import Path
import PySide6
from PySide6 import QtQuick
if sys.platform == "win32":  # the Shapes plugin doesn't find its library by itself there
    import ctypes
    ctypes.WinDLL(os.path.join(os.path.dirname(PySide6.__file__), "Qt6QuickShapes.dll"))
from PySide6.QtCore import QObject, QPoint, QPointF, Qt, QUrl, QLocale, QMetaObject
from PySide6.QtGui import QGuiApplication
from PySide6.QtQuick import QQuickView
from PySide6.QtTest import QTest

QLocale.setDefault(QLocale("pt_PT"))
app = QGuiApplication(sys.argv)
view = QQuickView()
view.setTitle("AzulejoOS (dados de exemplo)")
problems = []
view.engine().warnings.connect(lambda ws: problems.extend(w.toString() for w in ws))
view.setSource(QUrl.fromLocalFile(str(Path(__file__).with_name("Preview.qml"))))
if view.status() != QQuickView.Status.Ready:
    sys.exit("\n".join(e.toString() for e in view.errors()))
view.show()
if "--test" not in sys.argv:
    sys.exit(app.exec())

out = Path(sys.argv[sys.argv.index("--test") + 1]); out.mkdir(parents=True, exist_ok=True)
root, failed = view.rootObject(), []
metro = root.findChild(QObject, "metro")
def items(i):
    yield i
    for c in i.childItems(): yield from items(c)
def item(name): return next((i for i in items(root) if i.objectName() == name), None)
def at(name, fx=.5, fy=.5):
    i = item(name); assert i, "no " + name
    return i.mapToScene(QPointF(i.width() * fx, i.height() * fy)).toPoint()
def tap(name, **k): QTest.mouseClick(view, Qt.LeftButton, Qt.NoModifier, at(name, **k)); QTest.qWait(420)
def hold(name): p = at(name); QTest.mousePress(view, Qt.LeftButton, Qt.NoModifier, p); QTest.qWait(950); QTest.mouseRelease(view, Qt.LeftButton, Qt.NoModifier, p); QTest.qWait(250)
def shot(n): view.grabWindow().save(str(out / (n + ".png")))
def check(what, ok): print("ok  " if ok else "FAIL", what); ok or failed.append(what)
def js(v): return v.toVariant() if hasattr(v, "toVariant") else v
def tiles(): return js(metro.getTiles())
QTest.qWait(500)
QMetaObject.invokeMethod(root, "seed"); QTest.qWait(500)
check("default tiles", len(tiles()) == 14); shot("1-inicio")
tap("tile:org.omamobile.Phone"); check("tap launches", js(root.property("launched")) == ["org.omamobile.Phone"])
hold("tile:org.omamobile.Messages"); check("hold edits", metro.property("editing") and metro.property("selected") == "org.omamobile.Messages"); shot("2-editar")
check("hold does not launch", len(js(root.property("launched"))) == 1)
tap("resize:org.omamobile.Messages"); check("resize", tiles()[1]["size"] == "wide")
a, b = at("tile:org.omamobile.Messages", .4), at("tile:org.omamobile.Phone")
QTest.mousePress(view, Qt.LeftButton, Qt.NoModifier, a)
for s in range(1, 13): QTest.mouseMove(view, a + (b - a) * s / 12); QTest.qWait(20)
QTest.mouseRelease(view, Qt.LeftButton, Qt.NoModifier, b); QTest.qWait(400)
check("drag reorders", tiles()[0]["app"] == "org.omamobile.Messages")
tap("unpin:org.omamobile.Messages"); check("unpin", all(t["app"] != "org.omamobile.Messages" for t in tiles()))
check("changes ask for a save", root.property("saves") >= 3)
metro.goBack(); check("back leaves edit", not metro.property("editing"))
metro.showApps(); QTest.qWait(600); check("app page", metro.property("page") == 1); shot("3-apps")
tap("header:A"); check("jump list", metro.property("jumping")); shot("4-letras")
tap("jump:C"); check("jump closes", not metro.property("jumping"))
hold("app:org.omamobile.Contacts"); tap("pin:org.omamobile.Contacts"); check("menu unpins", all(t["app"] != "org.omamobile.Contacts" for t in tiles()))
metro.showApps(); QTest.qWait(600); hold("app:calc"); tap("pin:calc"); check("menu pins", tiles()[-1]["app"] == "calc" and metro.property("page") == 0)
metro.goHome(); QTest.qWait(7600); shot("5-virado")
check("no QML warnings: %s" % problems, not problems)
sys.exit(bool(failed))
