// SPDX-License-Identifier: MIT
import QtQuick
import Azulejo

App {
  id: app
  property var threads: []
  signal refreshed()
  function refresh() { threads = phone.conversations(); refreshed() }
  function when(ms) { var d = new Date(ms); return Qt.formatDateTime(d, d.toDateString() === new Date().toDateString() ? "HH:mm" : "d MMM") }
  Component.onCompleted: refresh()
  Connections { target: phone; function onDataChanged() { app.refresh() } function onFailed(why) { app.say(why) } }

  start: Component {
    Page {
      appTitle: "mensagens"; title: "conversas"
      ListView {
        anchors { fill: parent; leftMargin: Theme.margin; rightMargin: Theme.margin }
        clip: true; model: app.threads
        delegate: ListRow {
          required property var modelData
          objectName: "thread"
          title: modelData.name; subtitle: modelData.body || ""; detail: app.when(modelData.at)
          strong: modelData.unread > 0
          subtitleColor: modelData.unread > 0 ? Theme.accent : Theme.subtle
          onTapped: app.navigate(conversation, { threadId: modelData.id, who: modelData.name, group: modelData.people > 1 })
        }
      }
      Label { visible: app.threads.length === 0; x: Theme.margin; text: "Sem mensagens"; color: Theme.subtle; font.pixelSize: 22 }
      appBar: AppBarButton { objectName: "new"; glyph: "add"; text: "nova"; onTapped: app.navigate(compose) }
    }
  }

  Component {
    id: conversation
    Page {
      id: page
      property real threadId: 0
      property string who: ""
      property bool group: false
      property var messages: []
      function load() {
        messages = phone.thread(threadId)
        // Only what is on screen counts as read.
        var t = app.threads.find(function(x) { return x.id === page.threadId })
        if (t && t.unread > 0 && page.visible && Qt.application.state === Qt.ApplicationActive) phone.markRead(threadId)
        Qt.callLater(list.positionViewAtEnd)
      }
      Component.onCompleted: load()
      Connections { target: app; function onRefreshed() { page.load() } }
      appTitle: "mensagens"; title: who
      ListView {
        id: list
        anchors { left: parent.left; right: parent.right; top: parent.top; bottom: reply.top; margins: Theme.margin; topMargin: 0 }
        clip: true; spacing: 10; model: page.messages
        delegate: Item {
          id: row
          required property var modelData
          readonly property bool mine: modelData.direction === "out"
          objectName: "bubble"
          width: list.width; height: bubble.height
          Rectangle {
            id: bubble
            width: Math.min(row.width * 0.82, Math.max(90, body.implicitWidth + 24)); height: body.height + stamp.height + 18
            anchors.right: row.mine ? parent.right : undefined
            color: row.mine ? Qt.darker(Theme.accent, 1.5) : Theme.accent
            Label { id: body; x: 12; y: 8; width: parent.width - 24; text: row.modelData.body || "(anexo: abre na app da base)"; wrapMode: Text.Wrap; font.pixelSize: 18 }
            Label { id: stamp; anchors { right: parent.right; rightMargin: 12; top: body.bottom }
                    text: (({ sending: "a enviar · ", failed: "não enviada · " })[row.modelData.state] || "") + app.when(row.modelData.at); font.pixelSize: 12; opacity: 0.8 }
          }
        }
      }
      Item {
        id: reply
        anchors { left: parent.left; right: parent.right; bottom: parent.bottom; margins: Theme.margin }
        height: page.group ? 24 : 50
        Label { visible: page.group; text: "Responder a grupos ainda não é possível aqui"; color: Theme.subtle; font.pixelSize: 15 }
        TextBox { id: box; objectName: "reply"; visible: !page.group; anchors { left: parent.left; right: send.left; rightMargin: 8 } placeholder: "escreve uma mensagem"; onAccepted: send.tapped() }
        MetroButton { id: send; objectName: "send"; visible: !page.group; anchors.right: parent.right; width: 64; implicitWidth: 64; glyph: "send"; filled: true; onTapped: if (phone.replyTo(page.threadId, box.text)) box.text = "" }
      }
    }
  }

  Component {
    id: compose
    Page {
      id: page
      appTitle: "mensagens"; title: "nova"
      readonly property var matches: { var q = to.text.trim().toLowerCase(); return q === "" || /^[+\d\s]+$/.test(q) ? [] : phone.contacts().filter(function(p) { return p.name.toLowerCase().indexOf(q) >= 0 }).slice(0, 4) }
      property string chosen: ""
      Column {
        anchors { left: parent.left; right: parent.right; margins: Theme.margin }
        spacing: 12
        TextBox { id: to; objectName: "to"; width: parent.width; placeholder: "número ou nome"; onTextChanged: page.chosen = ""; Component.onCompleted: focusInput() }
        Label { visible: page.chosen !== ""; text: page.chosen; color: Theme.subtle }
        Repeater {
          model: page.chosen === "" ? page.matches : []
          delegate: ListRow { required property var modelData; objectName: "match"; title: modelData.name; subtitle: modelData.number; onTapped: { var n = modelData.number; to.text = modelData.name; page.chosen = n } }
        }
        TextBox { id: text; objectName: "text"; width: parent.width; height: 160; multiline: true; placeholder: "mensagem" }
      }
      appBar: AppBarButton {
        objectName: "sendNew"; glyph: "send"; text: "enviar"
        onTapped: {
          var n = page.chosen || (/^[+\d\s()-]+$/.test(to.text.trim()) ? to.text : "")
          if (!n) app.say("Escreve um número ou escolhe uma pessoa")
          else if (!text.text.trim()) app.say("A mensagem está vazia")
          else if (phone.sendText(n, text.text)) app.back()
        }
      }
    }
  }
}
