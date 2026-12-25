// SPDX-License-Identifier: MIT
import QtQuick
import Azulejo

App {
  id: app
  property var notes: { try { return JSON.parse(storage.get("notes", "[]")) } catch (e) { return [] } }

  function save(list) {
    notes = list
    storage.set("notes", JSON.stringify(list))
    if (list.length) tile.update(0, titleOf(list[0]), list[0].text.split("\n").slice(1).join(" "))
    else tile.clear()
  }
  function titleOf(note) { return note.text.trim().split("\n")[0] }
  // The newest edit goes first; an empty note is dropped.
  function put(id, text) {
    var rest = notes.filter(function(n) { return n.id !== id })
    save(text.trim() ? [{ id: id, text: text, at: Date.now() }].concat(rest) : rest)
  }

  start: Component {
    Page {
      appTitle: "notas"; title: "todas"
      ListView {
        anchors { fill: parent; leftMargin: Theme.margin; rightMargin: Theme.margin }
        clip: true
        model: app.notes
        delegate: ListRow {
          required property var modelData
          objectName: "note"
          title: app.titleOf(modelData)
          subtitle: modelData.text.trim().split("\n").slice(1).join(" ")
          detail: Qt.formatDate(new Date(modelData.at), "d MMM")
          onTapped: app.navigate(editor, { noteId: modelData.id, initial: modelData.text })
        }
      }
      Label { visible: app.notes.length === 0; x: Theme.margin; text: "Ainda não há notas"; color: Theme.subtle; font.pixelSize: 22 }
      appBar: AppBarButton { objectName: "new"; glyph: "add"; text: "nova"; onTapped: app.navigate(editor, { noteId: String(Date.now()), initial: "" }) }
    }
  }

  Component {
    id: editor
    Page {
      id: page
      property string noteId: ""
      property string initial: ""
      property bool gone: false
      appTitle: "notas"; title: "nota"
      function store() { if (!gone && box.text !== initial) { initial = box.text; app.put(noteId, box.text) } }
      function back() { store(); return false }
      TextBox { id: box; objectName: "editor"; multiline: true; anchors { fill: parent; margins: Theme.margin; topMargin: 0 } text: page.initial; Component.onCompleted: focusInput() }
      // Kept while typing, so a closed window loses nothing.
      Timer { interval: 1000; repeat: true; running: true; onTriggered: page.store() }
      appBar: [
        AppBarButton { objectName: "done"; glyph: "check"; text: "guardar"; onTapped: app.back() },
        AppBarButton { objectName: "remove"; glyph: "delete"; text: "apagar"; onTapped: { page.gone = true; app.put(page.noteId, ""); app.back() } }
      ]
    }
  }
}
