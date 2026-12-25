// SPDX-License-Identifier: MIT
import QtQuick

// The outlined button that fills when pressed; `filled` for the main one.
Rectangle {
  id: button
  property string text: ""
  property string glyph: ""
  property bool filled: false
  property bool on: false
  property color tint: Theme.accent
  signal tapped()
  implicitWidth: Math.max(110, row.width + 36)
  implicitHeight: 50
  opacity: enabled ? 1 : 0.4
  color: touch.pressed ? Theme.foreground : filled ? tint : on ? Theme.foreground : "transparent"
  border { width: filled ? 0 : 2; color: Theme.foreground }
  readonly property color ink: touch.pressed || (on && !filled) ? "black" : Theme.foreground
  scale: touch.pressed ? 0.97 : 1
  Row {
    id: row
    anchors.centerIn: parent
    spacing: 8
    Glyph { name: button.glyph; color: button.ink; anchors.verticalCenter: parent.verticalCenter }
    Label { text: button.text; color: button.ink; visible: text !== ""; anchors.verticalCenter: parent.verticalCenter }
  }
  MouseArea { id: touch; anchors.fill: parent; onClicked: button.tapped() }
}
