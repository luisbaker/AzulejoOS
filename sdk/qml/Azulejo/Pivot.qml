// SPDX-License-Identifier: MIT
import QtQuick

// Pages side by side under large headers: swipe, or tap a header.
//   Pivot { PivotItem { header: "tudo" ... } PivotItem { header: "lidas" ... } }
Item {
  id: pivot
  default property alias items: strip.data
  property int current: 0
  property bool interactive: true
  readonly property var pages: strip.children
  function select(i) { current = Math.max(0, Math.min(pages.length - 1, i)) }

  Item {
    id: headers
    width: parent.width; height: 62
    clip: true
    Row {
      id: names
      spacing: 20
      x: { var c = heads.count > pivot.current ? heads.itemAt(pivot.current) : null; return Theme.margin - (c ? c.x : 0) }
      Behavior on x { NumberAnimation { duration: 280; easing.type: Easing.OutCubic } }
      Repeater {
        id: heads
        model: pivot.pages.length
        delegate: Label {
          required property int index
          objectName: "pivot:" + index
          text: pivot.pages[index].header
          font.pixelSize: 44; font.weight: Font.Light
          color: index === pivot.current ? Theme.foreground : "#5a5a5a"
          MouseArea { anchors.fill: parent; onClicked: pivot.select(parent.index) }
        }
      }
    }
  }
  Item {
    id: body
    anchors { top: headers.bottom; topMargin: 10; left: parent.left; right: parent.right; bottom: parent.bottom }
    clip: true
    Item {
      id: strip
      height: parent.height
      width: body.width * Math.max(1, children.length)
      x: -pivot.current * body.width + drag.dx
      Behavior on x { enabled: !drag.active; NumberAnimation { duration: 280; easing.type: Easing.OutCubic } }
      function lay() { for (var i = 0; i < children.length; i++) { children[i].x = i * body.width; children[i].width = body.width; children[i].height = height } }
      onChildrenChanged: lay()
      onWidthChanged: lay()
      onHeightChanged: lay()
    }
    DragHandler {
      id: drag
      target: null
      enabled: pivot.interactive
      yAxis.enabled: false
      readonly property real dx: active ? activeTranslation.x : 0
      property real last: 0
      onActiveTranslationChanged: if (active) last = activeTranslation.x
      onActiveChanged: {
        if (active) { last = 0; return }
        if (last < -body.width / 5) pivot.select(pivot.current + 1)
        else if (last > body.width / 5) pivot.select(pivot.current - 1)
      }
    }
  }
}
