# SPDX-License-Identifier: MIT
"""The SDK's own tests, away from the user's files.  python tests/test_sdk.py [SHOTS]"""
import json, os, sqlite3, sys, tempfile, zipfile
from pathlib import Path
tmp = Path(tempfile.mkdtemp())
for var in ("XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CONFIG_HOME"): os.environ[var] = str(tmp / var)
ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT / "sdk"))
from PySide6.QtCore import QPointF, Qt, QMetaObject
from PySide6.QtGui import QGuiApplication
from PySide6.QtTest import QTest
from azulejo import packages, paths, runner, telephony
app = QGuiApplication([])
failed, shots = [], Path(sys.argv[1]) if len(sys.argv) > 1 else None
if shots: shots.mkdir(parents=True, exist_ok=True)
def check(what, ok): print("ok  " if ok else "FAIL", what); ok or failed.append(what)
def refuses(what, f):
    try: f()
    except packages.Invalid: check(what, True)
    else: check(what, False)

# ---- packages
azl = packages.package(ROOT / "apps/notas", tmp / "n.azl")
m = packages.install(azl)
check("install", (paths.APPS / "azulejo.notas/Main.qml").is_file() and "StartupWMClass=azulejo.notas" in (paths.DATA / "applications/azulejo.notas.desktop").read_text(encoding="utf-8"))
packages.install(azl); check("install again", len(list(paths.APPS.iterdir())) == 1)
bad = tmp / "bad.azl"
with zipfile.ZipFile(bad, "w") as z: z.writestr("../evil.txt", "x")
refuses("path escape refused", lambda: packages.install(bad)); check("nothing written outside", not list(tmp.rglob("evil.txt")))
(tmp / "x").mkdir(); (tmp / "x/azulejo.json").write_text('{"id":"../x","name":"a\\nExec=evil","version":"1"}'); refuses("bad manifest refused", lambda: packages.manifest(tmp / "x"))
packages.remove("azulejo.notas"); check("remove", not (paths.APPS / "azulejo.notas").exists()); refuses("remove outside refused", lambda: packages.remove("../.."))

# ---- reading the phone's own stores
book = paths.DATA / "contacts/default"; book.mkdir(parents=True)
(book / "a.vcf").write_text("BEGIN:VCARD\r\nFN:Zé Silva\\, Lda\r\nitem1.TEL;TYPE=cell:+351 912 345 678\r\nEND:VCARD\r\n", encoding="utf-8", newline="")
check("vCard", telephony.read_contacts(paths.DATA / "contacts") == [{"name": "Zé Silva, Lda", "number": "+351 912 345 678"}])
check("same number", telephony.same_number("912345678", "+351912345678") and not telephony.same_number("112", "9112"))
store = paths.DATA / "omatel"; store.mkdir()
schema = ROOT.parent / "omatel/crates/omatel-store/src"
if schema.is_dir():  # the real schema, when its source is here
    import re
    for db, src in (("calls.db", "calls.rs"), ("messages.db", "messages.rs")):
        code = (schema / src).read_text(encoding="utf-8")
        first = re.search(r'"(CREATE TABLE.*?)",\n', code, re.S).group(1)
        con = sqlite3.connect(store / db); con.executescript(first)
        if db == "calls.db": con.execute("INSERT INTO calls (number, raw_number, direction, outcome, started_at) VALUES ('+351912345678','912345678','in','missed',5)")
        else:
            con.execute("INSERT INTO conversations (id,address,last_at,created_at) VALUES (1,'+351912345678',9,1)")
            con.execute("INSERT INTO participants (conversation_id,number,raw_number) VALUES (1,'+351912345678','912345678')")
            con.execute("INSERT INTO messages (conversation_id,direction,body,at,state) VALUES (1,'in','olá',9,'received')")
        con.commit(); con.close()
    p = telephony.Phone(False)
    check("real call log", p.log()[0]["name"] == "Zé Silva, Lda" and p.log()[0]["outcome"] == "missed")
    c = p.conversations()[0]; check("real conversations", (c["name"], c["body"], c["unread"]) == ("Zé Silva, Lda", "olá", 1)); check("real thread", p.thread(1)[0]["body"] == "olá")
    p._poll.stop()
else: print("skip real schema: no omatel source beside this folder")

# ---- the apps
def items(i):
    yield i
    for c in i.childItems(): yield from items(c)
class Run:
    def __init__(self, ref):
        m, folder = packages.find(str(ROOT / ref)); self.ref = ref
        self.view = runner.load(m["id"], folder, m, True); assert self.view.status() == self.view.Status.Ready, [e.toString() for e in self.view.errors()]
        self.view.show(); self.phone = self.view.objects["phone"]; QTest.qWait(500)
    def all(self, n): return [i for i in items(self.view.rootObject()) if i.objectName() == n and i.isVisible()]
    def tap(self, n, k=0):
        i = self.all(n)[k]; QTest.mouseClick(self.view, Qt.LeftButton, Qt.NoModifier, i.mapToScene(QPointF(i.width() / 2, i.height() / 2)).toPoint()); QTest.qWait(330)
    def type(self, n, text): self.tap(n); [f for f in items(self.all(n)[0]) if f.metaObject().className().startswith("QQuickTextEdit")][0].insert(0, text); QTest.qWait(60)
    def text(self, n): return self.all(n)[0].property("text")
    def shot(self, n): shots and self.view.grabWindow().save(str(shots / (n + ".png")))
    def end(self): check(f"{self.ref}: no warnings {self.view.problems}", not self.view.problems); self.view.close()

t = Run("apps/telefone"); check("call log", len(t.all("log")) == 2); t.shot("tel-1")
t.tap("pivot:1")
for k in "112": t.tap("key:" + k)
t.tap("dial"); check("112 is refused with a warning", "emergência" in t.text("toastText") and not t.all("callScreen")); t.shot("tel-2")
t.tap("toast"); check("a tap closes the warning", not t.all("toast"))

t.tap("pivot:2"); t.tap("person", 1); check("dialing", t.text("callState") == "a chamar" and t.text("callName").startswith("Mãe"))
QTest.qWait(1300); check("timer", t.text("callState").startswith("0:")); t.tap("mute"); check("mute", t.phone.property("muted")); t.shot("tel-3")
t.tap("end"); check("hang up", not t.all("callScreen"))
t.phone.backend.ring(); QTest.qWait(100); check("incoming", t.text("callState") == "a receber chamada"); t.shot("tel-4"); t.tap("answer"); check("answered", t.text("callState").startswith("0:")); t.tap("end"); t.end()

s = Run("apps/mensagens"); check("conversations", len(s.all("thread")) == 2); s.shot("sms-1")
s.tap("thread", 0); n = len(s.all("bubble")); s.type("reply", "Tem sim!"); s.tap("send"); check("reply", len(s.all("bubble")) == n + 1); s.shot("sms-2")
QTest.keyClick(s.view, Qt.Key_Escape); QTest.qWait(300); check("back", len(s.all("thread")) == 2)
s.tap("new"); s.type("to", "Mãe"); s.tap("match"); s.type("text", "Olá"); s.tap("sendNew"); check("new text", len(s.all("thread")) == 3); s.end()

o = Run("apps/notas"); o.tap("new"); o.type("editor", "Compras\nLeite, pão"); o.shot("notas"); o.tap("done"); check("note saved", len(o.all("note")) == 1)
live = json.loads((paths.TILES / "azulejo.notas.json").read_text(encoding="utf-8")); check("live tile file", live["title"] == "Compras" and live["body"] == "Leite, pão"); o.end()
o = Run("apps/notas"); check("note kept", len(o.all("note")) == 1); o.tap("note"); o.tap("remove"); check("note removed", not o.all("note") and not (paths.TILES / "azulejo.notas.json").exists()); o.end()
e = Run("sdk/template"); e.tap("count"); check("template", e.view.rootObject().property("current").property("count") == 1); e.end()
print(len(failed), "failed"); sys.exit(bool(failed))
