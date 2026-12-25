// SPDX-License-Identifier: MIT
import QtQuick

// One screen: the app's name in small capitals, a big title, the content and
// a bar of AppBarButtons at the bottom.
Item {
  id: page
  property string appTitle: ""
  property string title: ""
  default property alias content: body.data
  property alias appBar: bar.data
  property var app: null            // set by App.navigate
  function back() { return false }  // override: true when Back was used here
  Rectangle { anchors.fill: parent; color: Theme.background }
  Label { id: small; x: Theme.margin; y: 12; text: page.appTitle.toUpperCase(); font.pixelSize: 14; font.weight: Font.DemiBold; visible: page.appTitle !== "" }
  Label { id: big; x: Theme.margin - 2; y: 30; width: parent.width - 2 * x; height: page.title ? 64 : 0; text: page.title; font.pixelSize: 48; font.weight: Font.Light; visible: page.title !== "" }
  Item { id: body; anchors { top: page.title ? big.bottom : small.visible ? small.bottom : parent.top; topMargin: page.title ? 8 : 4; left: parent.left; right: parent.right; bottom: chrome.top } }
  Rectangle {
    id: chrome
    anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
    height: bar.visibleChildren.length ? 74 : 0
    color: Theme.chrome
    Row { id: bar; anchors.horizontalCenter: parent.horizontalCenter }
  }
}
