// SPDX-License-Identifier: MIT
import QtQuick

// The root of an app: a stack of pages with the turning-page animation.
// Back (the phone's gesture sends Escape) pops a page; on the first one it
// goes home.
//   App { start: Component { Page { ... } } }
Item {
  id: app
  width: 480; height: 952
  property Component start: null
  property var stack: []
  readonly property Item current: stack.length ? stack[stack.length - 1] : null
  default property alias overlay: over.data

  function navigate(component, properties) {
    var p = component.createObject(pages, Object.assign({ app: app }, properties || {}))
    if (!p) { console.warn(component.errorString()); return null }
    p.width = Qt.binding(function() { return pages.width })
    p.height = Qt.binding(function() { return pages.height })
    if (current) current.visible = false
    stack = stack.concat([p])
    turn.from = 60; turn.restart(); fade.restart()
    return p
  }
  function back() {
    if (current && current.back()) return
    if (stack.length < 2) { system.goHome(); return }
    var gone = current
    stack = stack.slice(0, -1)
    current.visible = true
    gone.visible = false
    gone.destroy()
    turn.from = -60; turn.restart(); fade.restart()
  }
  function say(text) { toast.text = text; toastTimer.restart() }

  focus: true
  Keys.onEscapePressed: back()
  Keys.onBackPressed: back()
  Component.onCompleted: if (start) navigate(start)

  Rectangle { anchors.fill: parent; color: Theme.background }
  Item {
    id: pages
    anchors.fill: parent
    transform: Rotation { id: hinge; origin.x: 0; origin.y: pages.height / 2; axis { x: 0; y: 1; z: 0 } }
    NumberAnimation { id: turn; target: hinge; property: "angle"; to: 0; duration: 260; easing.type: Easing.OutCubic }
    NumberAnimation { id: fade; target: pages; property: "opacity"; from: 0; to: 1; duration: 200 }
  }
  Item { id: over; anchors.fill: parent }

  Rectangle {
    objectName: "toast"
    visible: toastTimer.running
    width: parent.width; height: toast.height + 28
    color: Theme.accent
    z: 100
    Label { id: toast; objectName: "toastText"; x: Theme.margin; y: 14; width: parent.width - 2 * x; wrapMode: Text.Wrap; font.pixelSize: 17 }
    Timer { id: toastTimer; interval: 5000 }
    MouseArea { anchors.fill: parent; onClicked: toastTimer.stop() }
  }
}
