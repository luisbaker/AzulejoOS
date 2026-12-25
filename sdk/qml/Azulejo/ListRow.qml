// SPDX-License-Identifier: MIT
import QtQuick

Item {
  id: row
  property string title: ""
  property string subtitle: ""
  property string detail: ""
  property color subtitleColor: Theme.subtle
  property bool strong: false
  signal tapped()
  signal held()
  width: ListView.view ? ListView.view.width : parent ? parent.width : 0
  height: 72
  transform: Rotation {   // the tilt towards the finger
    origin.x: row.width / 2; origin.y: row.height / 2
    axis { x: 0; y: 1; z: 0 }
    angle: touch.pressed ? (touch.mouseX - row.width / 2) / row.width * 10 : 0
    Behavior on angle { NumberAnimation { duration: 90 } }
  }
  Label { id: head; y: 8; width: parent.width - side.width - 12; text: row.title; font.pixelSize: 24; font.weight: row.strong ? Font.DemiBold : Font.Light }
  Label { id: side; anchors { right: parent.right; baseline: head.baseline } text: row.detail; font.pixelSize: 14; color: Theme.subtle }
  Label { anchors.top: head.bottom; width: parent.width; text: row.subtitle.replace(/\s+/g, " "); font.pixelSize: 15; color: row.subtitleColor }
  MouseArea { id: touch; anchors.fill: parent; onClicked: row.tapped(); onPressAndHold: row.held() }
}
