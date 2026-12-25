// SPDX-License-Identifier: MIT
import QtQuick

// For Page.appBar: a round icon with its label under it.
Item {
  id: button
  property string glyph: ""
  property string text: ""
  signal tapped()
  width: 84; height: 72
  opacity: enabled ? 1 : 0.4
  Rectangle {
    y: 8; width: 40; height: 40; radius: 20
    anchors.horizontalCenter: parent.horizontalCenter
    color: touch.pressed ? Theme.accent : "transparent"
    border { width: 2; color: Theme.foreground }
    Glyph { anchors.centerIn: parent; width: 22; height: 22; name: button.glyph }
  }
  Label { anchors { bottom: parent.bottom; bottomMargin: 3; horizontalCenter: parent.horizontalCenter } text: button.text; font.pixelSize: 12 }
  MouseArea { id: touch; anchors.fill: parent; onClicked: button.tapped() }
}
