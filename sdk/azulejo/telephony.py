# SPDX-License-Identifier: MIT
"""Calls, texts, contacts and the SIM, for apps.

On the phone this talks to omatel-agent (org.omamobile.Phone1 and Messages1),
which owns the modem's calls and the stores; the stores are only read here.
FakeBackend stands in on a PC: it places no call and sends no text.
"""
import json
import re
import shutil
import sqlite3
import threading
import time
from pathlib import Path

from PySide6.QtCore import Property, QObject, QProcess, QTimer, Signal, Slot

from . import paths

EMERGENCY = {"112", "911", "999", "000", "110", "118", "119", "08", "115", "117"}
EMERGENCY_TEXT = ("As chamadas de emergência (112, 911) ainda não funcionam neste telemóvel. "
                  "Usa outro telemóvel.")
ERRORS = {"EmergencyUnsupported": EMERGENCY_TEXT, "NoModem": "Sem modem ou sem SIM",
          "InvalidNumber": "Número inválido", "NoSuchCall": "A chamada já terminou"}


def digits(number):
    return re.sub(r"[^\d+*#]", "", number or "")


def same_number(a, b):
    a, b = digits(a).lstrip("+"), digits(b).lstrip("+")
    return a == b or (len(a) >= 9 and len(b) >= 9 and a[-9:] == b[-9:])


def read_contacts(base):
    """[{name, number}] from a vCard folder, one row per number."""
    rows = []
    for f in sorted(Path(base).glob("*/*.vcf")):
        try:
            text = f.read_text(encoding="utf-8", errors="replace")
        except OSError:
            continue
        name, numbers = "", []
        for line in re.sub(r"\r?\n[ \t]", "", text).splitlines():
            key, _, value = line.partition(":")
            field = key.split(";")[0].split(".")[-1].upper()
            if field == "FN":
                name = re.sub(r"\\([,;\\])", r"\1", value).strip()
            elif field == "TEL":
                numbers.append(value.removeprefix("tel:").strip())
        rows += [{"name": name or n, "number": n} for n in numbers if n]
    return sorted(rows, key=lambda r: r["name"].casefold())


def query(db, sql, args=()):
    """Rows of a read-only query; [] while the store doesn't exist."""
    if not Path(db).is_file():
        return []
    con = sqlite3.connect(Path(db).as_uri() + "?mode=ro", uri=True, timeout=2)
    try:
        con.row_factory = sqlite3.Row
        return [dict(r) for r in con.execute(sql, args)]
    except sqlite3.Error as e:
        print("azulejo: store:", e)
        return []
    finally:
        con.close()


class RealBackend:
    def __init__(self, owner):
        self.owner = owner
        self.store = paths.DATA / "omatel"
        self.processes = [self.follow(["omamobile-call-watch", "--observe"], owner.on_calls),
                          self.follow(["omamobile-cell-watch"], owner.on_network)]

    def follow(self, argv, handler):
        """Run a watcher and hand over each JSON line; start it again if it ends."""
        if not shutil.which(argv[0]):
            return None
        p = QProcess(self.owner)
        p.setProcessChannelMode(QProcess.ProcessChannelMode.ForwardedErrorChannel)

        def read():
            while p.canReadLine():
                try:
                    handler(json.loads(bytes(p.readLine().data())))
                except ValueError:
                    pass
        p.readyReadStandardOutput.connect(read)
        p.finished.connect(lambda *_: QTimer.singleShot(5000, lambda: p.start(argv[0], argv[1:])))
        p.start(argv[0], argv[1:])
        return p

    def call(self, service, method, *args):
        def work():
            try:
                import dbus
                bus = dbus.SessionBus(private=True)
                try:
                    name = f"org.omamobile.{service}"
                    obj = bus.get_object(name, "/" + name.replace(".", "/"), introspect=False)
                    getattr(obj, method)(*args, dbus_interface=name, timeout=30)
                finally:
                    bus.close()
                self.owner.done.emit(method, "")
            except Exception as e:  # noqa: BLE001 (reported to the app)
                kind = str(getattr(e, "get_dbus_name", lambda: "")()).rsplit(".", 1)[-1]
                self.owner.done.emit(method, ERRORS.get(kind, f"Não foi possível ({kind or type(e).__name__})"))
        threading.Thread(target=work, daemon=True).start()

    def dial(self, n): self.call("Phone1", "Dial", n)
    def answer(self, i): self.call("Phone1", "Answer", i)
    def decline(self, i): self.call("Phone1", "Decline", i)
    def hangup(self, i): self.call("Phone1", "Hangup", i)
    def tones(self, i, k): self.call("Phone1", "SendDtmf", i, k)
    def mute(self, on): self.call("Phone1", "SetMute", on)
    def route(self, r): self.call("Phone1", "SetRoute", r)
    def seen(self): self.call("Phone1", "MarkMissedSeen")
    def send(self, n, t): self.call("Messages1", "Send", n, t)
    def reply(self, c, t):
        import dbus
        self.call("Messages1", "SendToConversation", dbus.Int64(c), t)
    def read(self, c):
        import dbus
        self.call("Messages1", "MarkRead", dbus.Int64(c))

    def contacts(self): return read_contacts(paths.DATA / "contacts")

    def log(self):
        return query(self.store / "calls.db",
                     "SELECT raw_number AS number, direction, outcome, started_at AS at, duration, seen "
                     "FROM calls ORDER BY started_at DESC LIMIT 200")

    def conversations(self):
        return query(self.store / "messages.db", """
            SELECT c.id, c.title, c.address,
              (SELECT group_concat(p.raw_number, ', ') FROM participants p WHERE p.conversation_id = c.id) AS number,
              (SELECT count(*) FROM participants p WHERE p.conversation_id = c.id) AS people,
              (SELECT m.body FROM messages m WHERE m.conversation_id = c.id ORDER BY m.at DESC, m.id DESC LIMIT 1) AS body,
              c.last_at AS at,
              (SELECT count(*) FROM messages m WHERE m.conversation_id = c.id AND m.direction = 'in' AND m.read = 0) AS unread
            FROM conversations c WHERE c.archived = 0 AND c.last_at > 0 ORDER BY c.last_at DESC LIMIT 200""")

    def thread(self, c):
        return query(self.store / "messages.db",
                     "SELECT * FROM (SELECT id, direction, body, at, state FROM messages WHERE conversation_id = ? "
                     "ORDER BY at DESC, id DESC LIMIT 300) ORDER BY at, id", (int(c),))


class FakeBackend:
    """Made-up people and a pretend modem."""

    def __init__(self, owner):
        self.owner = owner
        now = int(time.time() * 1000)
        self.people = [{"name": "Ana (exemplo)", "number": "+351 900 000 001"},
                       {"name": "Mãe (exemplo)", "number": "+351 900 000 002"},
                       {"name": "Rui (exemplo)", "number": "+351 900 000 003"}]
        self.calls = [{"number": "+351900000002", "direction": "in", "outcome": "missed", "at": now - 600000, "duration": 0, "seen": 0},
                      {"number": "+351900000001", "direction": "out", "outcome": "answered", "at": now - 7200000, "duration": 184, "seen": 1}]
        self.threads = {1: {"number": "+351900000001", "unread": 1, "messages": [
                            {"id": 1, "direction": "out", "body": "Já experimentei o AzulejoOS", "at": now - 500000, "state": "sent"},
                            {"id": 2, "direction": "in", "body": "E tem live tiles?", "at": now - 400000, "state": "received"}]},
                        2: {"number": "+351900000003", "unread": 0, "messages": [
                            {"id": 3, "direction": "in", "body": "Até amanhã!", "at": now - 90000000, "state": "received"}]}}
        self.current, self.muted, self.speaker = None, False, False
        QTimer.singleShot(0, lambda: owner.on_network({"modem": True, "state": "registered", "strength": 75, "tech": "5G", "roaming": False}))
        self.report()

    def report(self):
        self.owner.on_calls({"agent": True, "calls": [self.current] if self.current else [], "muted": self.muted,
                             "route": "speaker" if self.speaker else "earpiece", "audioRouting": True})

    def dial(self, n):
        now = int(time.time() * 1000)
        self.current = {"id": "sim", "number": n, "name": "", "direction": "outgoing", "state": "ringing-out",
                        "startedMs": now, "answeredMs": 0}
        self.report()
        self.owner.done.emit("Dial", "")
        QTimer.singleShot(1200, self.connected)

    def connected(self):
        if self.current:
            self.current = {**self.current, "state": "active", "answeredMs": int(time.time() * 1000)}
            self.report()

    def ring(self):
        self.current = {"id": "sim", "number": "+351900000002", "name": "", "direction": "incoming", "state": "ringing-in",
                        "startedMs": int(time.time() * 1000), "answeredMs": 0}
        self.report()

    def answer(self, i): self.connected()
    def hangup(self, i):
        if c := self.current:
            took = int(time.time() * 1000) - c["answeredMs"] if c["answeredMs"] else 0
            incoming = c["direction"] == "incoming"
            self.calls.insert(0, {"number": c["number"], "direction": "in" if incoming else "out", "at": c["startedMs"], "seen": 1,
                                  "outcome": "answered" if took else "rejected" if incoming else "unanswered", "duration": took // 1000})
        self.current = None
        self.report()
        self.owner.done.emit("Hangup", "")
    decline = hangup
    def tones(self, i, k): pass
    def mute(self, on): self.muted = on; self.report()
    def route(self, r): self.speaker = r == "speaker"; self.report()
    def seen(self):
        for c in self.calls: c["seen"] = 1
        self.owner.done.emit("MarkMissedSeen", "")
    def send(self, n, t):
        c = next((k for k, v in self.threads.items() if same_number(v["number"], n)), None)
        if c is None:
            c = max(self.threads) + 1
            self.threads[c] = {"number": n, "unread": 0, "messages": []}
        self.reply(c, t)
    def reply(self, c, t):
        self.threads[int(c)]["messages"].append({"id": time.time_ns(), "direction": "out", "body": t, "at": int(time.time() * 1000), "state": "sent"})
        self.owner.done.emit("Send", "")
    def read(self, c): self.threads[int(c)]["unread"] = 0; self.owner.done.emit("MarkRead", "")
    def contacts(self): return self.people
    def log(self): return [dict(c) for c in self.calls]
    def conversations(self):
        rows = [{"id": k, "title": "", "address": v["number"], "number": v["number"], "people": 1, "unread": v["unread"],
                 "body": v["messages"][-1]["body"], "at": v["messages"][-1]["at"]} for k, v in self.threads.items() if v["messages"]]
        return sorted(rows, key=lambda r: -r["at"])
    def thread(self, c): return [dict(m) for m in self.threads[int(c)]["messages"]] if int(c) in self.threads else []


class Phone(QObject):
    """`phone` in an app's QML."""
    callsChanged = Signal()
    networkChanged = Signal()
    dataChanged = Signal()          # the log, the texts or the contacts
    failed = Signal(str)            # words for the user
    done = Signal(str, str)         # from any thread: (method, error)

    def __init__(self, fake, parent=None):
        super().__init__(parent)
        self._state, self._net, self._stamp = {"calls": []}, {"modem": False, "state": "none"}, None
        self._fake, self._contacts = fake, None
        self.done.connect(self._finished)
        self.backend = FakeBackend(self) if fake else RealBackend(self)
        self._poll = QTimer(self, interval=2000)
        self._poll.timeout.connect(self._watch_stores)
        if not fake:
            self._poll.start()

    def _finished(self, method, error):
        self.failed.emit(error) if error else self.dataChanged.emit()

    def _watch_stores(self):
        """The stores change under us (the agent writes them)."""
        stamp = []
        for f in ("calls.db", "calls.db-wal", "messages.db", "messages.db-wal"):
            try:
                s = (paths.DATA / "omatel" / f).stat()
                stamp.append((s.st_mtime_ns, s.st_size))
            except OSError:
                stamp.append(None)
        if stamp != self._stamp:
            self._stamp, self._contacts = stamp, None
            self.dataChanged.emit()

    def on_calls(self, state): self._state = state; self.callsChanged.emit()
    def on_network(self, net): self._net = net; self.networkChanged.emit()

    def _name(self, number):
        if self._contacts is None:
            self._contacts = self.backend.contacts()
        return next((c["name"] for c in self._contacts if same_number(c["number"], number)), "")

    @Property("QVariantList", notify=callsChanged)
    def calls(self):
        return [{**c, "name": c.get("name") or self._name(c["number"])} for c in self._state.get("calls", []) if c.get("state") != "terminated"]
    @Property(bool, notify=callsChanged)
    def muted(self): return bool(self._state.get("muted"))
    @Property(bool, notify=callsChanged)
    def speaker(self): return self._state.get("route") == "speaker"
    @Property("QVariantMap", notify=networkChanged)
    def network(self): return self._net
    @Property(bool, constant=True)
    def simulated(self): return self._fake

    @Slot(str, result=bool)
    def dial(self, number):
        n = digits(number)
        if n in EMERGENCY:
            self.failed.emit(EMERGENCY_TEXT)
            return False
        if not n:
            return False
        self.backend.dial(n)
        return True
    @Slot(str)
    def answer(self, call): self.backend.answer(call)
    @Slot(str)
    def decline(self, call): self.backend.decline(call)
    @Slot(str)
    def hangup(self, call): self.backend.hangup(call)
    @Slot(str, str)
    def tones(self, call, keys): self.backend.tones(call, keys)
    @Slot(bool)
    def setMuted(self, on): self.backend.mute(on)
    @Slot(bool)
    def setSpeaker(self, on): self.backend.route("speaker" if on else "earpiece")
    @Slot()
    def missedSeen(self): self.backend.seen()

    @Slot(result="QVariantList")
    def log(self): return [{**r, "name": self._name(r["number"])} for r in self.backend.log()]
    @Slot(result="QVariantList")
    def contacts(self):
        self._contacts = self.backend.contacts()
        return self._contacts
    @Slot(result="QVariantList")
    def conversations(self):
        return [{**r, "number": r["number"] or r["address"],
                 "name": r["title"] or self._name(r["number"] or r["address"]) or r["number"] or r["address"]} for r in self.backend.conversations()]
    @Slot("qlonglong", result="QVariantList")
    def thread(self, conversation): return self.backend.thread(conversation)
    @Slot("qlonglong")
    def markRead(self, conversation): self.backend.read(conversation)
    @Slot(str, str, result=bool)
    def sendText(self, number, text):
        if not digits(number) or not text.strip():
            return False
        if digits(number) in EMERGENCY:
            self.failed.emit(EMERGENCY_TEXT)
            return False
        self.backend.send(digits(number), text)
        return True
    @Slot("qlonglong", str, result=bool)
    def replyTo(self, conversation, text):
        if not text.strip():
            return False
        self.backend.reply(conversation, text)
        return True
