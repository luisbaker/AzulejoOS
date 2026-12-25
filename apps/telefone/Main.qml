// SPDX-License-Identifier: MIT
import QtQuick
import Azulejo

App {
  id: app
  property var log: []
  property var people: []
  readonly property var call: phone.calls.length ? phone.calls[0] : null
  readonly property string carrier: {
    var n = phone.network
    if (!n.modem) return "sem modem"
    return ({ "no-sim": "sem SIM", "locked": "SIM bloqueado por PIN", "off": "rádio desligado", "searching": "à procura de rede",
              "failed": "erro no modem" })[n.state] || ("rede " + (n.tech || "ligada") + (n.roaming ? " (roaming)" : ""))
  }
  function refresh() { log = phone.log(); people = phone.contacts() }
  function when(ms) { var d = new Date(ms); return Qt.formatDateTime(d, d.toDateString() === new Date().toDateString() ? "HH:mm" : "d MMM") }
  function outcome(r) {
    if (r.direction === "in") return r.outcome === "missed" ? "não atendida" : r.outcome === "rejected" ? "recusada" : r.outcome === "blocked" ? "bloqueada" : "recebida"
    return r.outcome === "answered" ? "efetuada" : "sem resposta"
  }
  Component.onCompleted: { refresh(); phone.missedSeen() }
  Connections { target: phone; function onDataChanged() { app.refresh() } function onFailed(why) { app.say(why) } }

  start: Component {
    Page {
      appTitle: "telefone · " + app.carrier
      Pivot {
        id: pivot
        objectName: "pivot"
        anchors.fill: parent
        PivotItem {
          header: "histórico"
          ListView {
            anchors { fill: parent; leftMargin: Theme.margin; rightMargin: Theme.margin }
            clip: true; model: app.log
            delegate: ListRow {
              required property var modelData
              objectName: "log"
              title: modelData.name || modelData.number || "Número privado"
              subtitle: app.outcome(modelData)
              subtitleColor: modelData.outcome === "missed" ? Theme.danger : Theme.subtle
              detail: app.when(modelData.at)
              onTapped: if (modelData.number) phone.dial(modelData.number)
            }
          }
          Label { visible: app.log.length === 0; x: Theme.margin; text: "Sem chamadas"; color: Theme.subtle; font.pixelSize: 22 }
        }
        PivotItem {
          header: "teclado"
          Item {
            id: pad
            anchors.fill: parent
            property string number: ""
            readonly property string known: { if (number.length < 6) return ""; var d = number.replace(/\D/g, ""); var p = app.people.find(function(x) { return x.number.replace(/\D/g, "").slice(-9) === d.slice(-9) }); return p ? p.name : "" }
            Label { objectName: "number"; x: Theme.margin; y: 6; width: parent.width - 90; text: pad.number; font.pixelSize: 40; font.weight: Font.Light; elide: Text.ElideLeft }
            Label { x: Theme.margin; y: 60; text: pad.known; color: Theme.subtle }
            Glyph {
              anchors { right: parent.right; rightMargin: Theme.margin; top: parent.top; topMargin: 16 }
              width: 34; height: 34; name: "backspace"; opacity: pad.number ? 1 : 0.3
              MouseArea { anchors.fill: parent; anchors.margins: -12; onClicked: pad.number = pad.number.slice(0, -1); onPressAndHold: pad.number = "" }
            }
            Grid {
              id: keys
              anchors { left: parent.left; right: parent.right; bottom: dial.top; margins: 8 }
              columns: 3; spacing: 6
              readonly property real keyHeight: Math.min(96, (pad.height - 170 - 18) / 4)
              Repeater {
                model: [["1", ""], ["2", "ABC"], ["3", "DEF"], ["4", "GHI"], ["5", "JKL"], ["6", "MNO"], ["7", "PQRS"], ["8", "TUV"], ["9", "WXYZ"], ["*", ""], ["0", "+"], ["#", ""]]
                delegate: Rectangle {
                  required property var modelData
                  objectName: "key:" + modelData[0]
                  width: (keys.width - 12) / 3; height: keys.keyHeight
                  color: touch.pressed ? Theme.accent : Theme.chrome
                  Label { anchors { horizontalCenter: parent.horizontalCenter; verticalCenter: parent.verticalCenter; verticalCenterOffset: -8 } text: modelData[0]; font.pixelSize: 34 }
                  Label { anchors { horizontalCenter: parent.horizontalCenter; bottom: parent.bottom; bottomMargin: 8 } text: modelData[1]; font.pixelSize: 13; color: Theme.subtle }
                  MouseArea { id: touch; anchors.fill: parent; onClicked: pad.number += modelData[0]; onPressAndHold: pad.number += modelData[0] === "0" ? "+" : modelData[0] }
                }
              }
            }
            MetroButton {
              id: dial
              objectName: "dial"
              anchors { left: parent.left; right: parent.right; bottom: parent.bottom; margins: 8 }
              height: 62; filled: true; glyph: "phone"; text: "ligar"
              enabled: pad.number !== ""
              onTapped: if (phone.dial(pad.number)) pad.number = ""
            }
          }
        }
        PivotItem {
          header: "pessoas"
          ListView {
            anchors { fill: parent; leftMargin: Theme.margin; rightMargin: Theme.margin }
            clip: true; model: app.people
            delegate: ListRow { required property var modelData; objectName: "person"; title: modelData.name; subtitle: modelData.number; onTapped: phone.dial(modelData.number) }
          }
          Label { visible: app.people.length === 0; x: Theme.margin; text: "Sem contactos"; color: Theme.subtle; font.pixelSize: 22 }
        }
      }
    }
  }

  // ---------------------------------------------------------------- the call
  Rectangle {
    objectName: "callScreen"
    anchors.fill: parent
    visible: !!app.call
    color: Theme.accent
    readonly property bool ringing: !!app.call && (app.call.state === "ringing-in" || app.call.state === "waiting")
    property bool pad: false
    property real now: Date.now()
    onVisibleChanged: pad = false
    Timer { interval: 500; repeat: true; running: parent.visible; triggeredOnStart: true; onTriggered: parent.now = Date.now() }
    MouseArea { anchors.fill: parent }

    Column {
      x: 24; y: 90; width: parent.width - 48; spacing: 4
      Label { objectName: "callState"; text: {
          if (!app.call) return ""
          if (app.call.state === "active" && app.call.answeredMs > 0) {
            var s = Math.max(0, Math.floor((parent.parent.now - app.call.answeredMs) / 1000))
            return Math.floor(s / 60) + ":" + String(s % 60).padStart(2, "0")
          }
          return ({ "dialing": "a marcar", "ringing-out": "a chamar", "ringing-in": "a receber chamada", "waiting": "chamada em espera", "held": "em pausa" })[app.call.state] || "em chamada"
        } font.pixelSize: 20 }
      Label { objectName: "callName"; width: parent.width; text: app.call ? app.call.name || app.call.number || "Número privado" : ""; font.pixelSize: 52; font.weight: Font.Light; wrapMode: Text.Wrap; maximumLineCount: 3 }
      Label { text: app.call && app.call.name ? app.call.number : ""; font.pixelSize: 20 }
    }
    Grid {
      id: tones
      visible: parent.pad && !parent.ringing
      anchors { left: parent.left; right: parent.right; bottom: actions.top; margins: 16 }
      columns: 3; spacing: 6
      Repeater {
        model: "123456789*0#".split("")
        delegate: MetroButton { required property string modelData; width: (tones.width - 12) / 3; height: 60; text: modelData; onTapped: phone.tones(app.call.id, modelData) }
      }
    }
    Column {
      id: actions
      anchors { left: parent.left; right: parent.right; bottom: parent.bottom; margins: 16; bottomMargin: 40 }
      spacing: 12
      Row {
        visible: !parent.parent.ringing
        spacing: 8
        readonly property real cell: (parent.width - 16) / 3
        MetroButton { objectName: "mute"; width: parent.cell; height: 60; glyph: "mic"; text: "silêncio"; on: phone.muted; onTapped: phone.setMuted(!phone.muted) }
        MetroButton { width: parent.cell; height: 60; glyph: "speaker"; text: "altifalante"; on: phone.speaker; onTapped: phone.setSpeaker(!phone.speaker) }
        MetroButton { width: parent.cell; height: 60; text: "teclado"; on: parent.parent.parent.pad; onTapped: parent.parent.parent.pad = !parent.parent.parent.pad }
      }
      MetroButton { objectName: "answer"; visible: parent.parent.ringing; width: parent.width; height: 66; filled: true; tint: "#008A00"; glyph: "phone"; text: "atender"; onTapped: phone.answer(app.call.id) }
      MetroButton { objectName: "end"; width: parent.width; height: 66; filled: true; tint: "#A20025"; text: parent.parent.ringing ? "recusar" : "desligar"
                    onTapped: parent.parent.ringing ? phone.decline(app.call.id) : phone.hangup(app.call.id) }
    }
  }
}
