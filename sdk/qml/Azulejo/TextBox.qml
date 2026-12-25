// SPDX-License-Identifier: MIT
import QtQuick

// White when focused, as on Windows Phone. `multiline` for longer text.
Rectangle {
  id: box
  property alias text: edit.text
  property string placeholder: ""
  property bool multiline: false
  property alias inputMethodHints: edit.inputMethodHints
  signal accepted()
  function focusInput() { edit.forceActiveFocus() }
  implicitHeight: multiline ? 200 : 48
  color: edit.activeFocus ? "white" : "#cccccc"
  border { width: 2; color: edit.activeFocus ? Theme.accent : "transparent" }
  clip: true
  Flickable {
    id: view
    anchors { fill: parent; margins: 10 }
    contentWidth: width
    contentHeight: edit.height
    TextEdit {
      id: edit
      width: view.width
      height: Math.max(view.height, contentHeight)
      color: "black"
      selectionColor: Theme.accent
      font.family: Theme.font
      font.pixelSize: 19
      textFormat: TextEdit.PlainText
      wrapMode: TextEdit.Wrap
      verticalAlignment: box.multiline ? TextEdit.AlignTop : TextEdit.AlignVCenter
      Keys.onPressed: function(e) {
        if (!box.multiline && (e.key === Qt.Key_Return || e.key === Qt.Key_Enter)) { e.accepted = true; box.accepted() }
      }
      onCursorRectangleChanged: {
        if (cursorRectangle.y < view.contentY) view.contentY = cursorRectangle.y
        else if (cursorRectangle.y + cursorRectangle.height > view.contentY + view.height)
          view.contentY = cursorRectangle.y + cursorRectangle.height - view.height
      }
    }
  }
  Label { anchors { left: parent.left; leftMargin: 10; verticalCenter: box.multiline ? undefined : parent.verticalCenter; top: box.multiline ? parent.top : undefined; topMargin: 10 }
          text: box.placeholder; color: "#666"; visible: edit.text === "" && !edit.activeFocus }
}
