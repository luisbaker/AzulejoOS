// SPDX-License-Identifier: MIT
import QtQuick
import QtQml.Models
import "Model.js" as Model

// The whole interface, with no Quickshell in it, so it also runs on a PC
// (preview/). Home.qml feeds it on the phone.
Item {
  id: root

  property var apps: []            // [{ id, name, icon }]
  property var info: ({})          // { now, battery, weather, media, notifications, appTiles }
  property string accent: Model.ACCENTS[0]
  property bool active: true       // on screen: live tiles run
  property int bottomInset: 0      // the dock's strip
  property int columns: Model.COLUMNS   // these three: device/<codename>/device.json
  property real sideMargin: 10
  property real topMargin: 10
  onColumnsChanged: repack()
  property bool editing: false
  property bool jumping: false
  readonly property int page: pager.currentIndex
  readonly property bool canGoBack: editing || jumping || page > 0
  readonly property var words: Model.words(Qt.locale().name)
  readonly property string fontFamily: {
    var have = Qt.fontFamilies(), want = ["Selawik", "Segoe UI", "Open Sans", "Noto Sans"]
    for (var i = 0; i < want.length; i++) if (have.indexOf(want[i]) >= 0) return want[i]
    return Qt.application.font.family
  }
  readonly property var appsById: {
    var map = {}
    apps.forEach(function(a) { map[a.id] = a })
    return map
  }

  signal launch(string appId)
  signal changed()                 // the layout or the accent: save it

  function setTiles(list) { tiles.clear(); list.forEach(function(t) { tiles.append({ app: t.app, size: t.size, cx: 0, cy: 0 }) }); repack() }
  function getTiles() {
    var out = []
    for (var i = 0; i < tiles.count; i++) out.push({ app: tiles.get(i).app, size: tiles.get(i).size })
    return out
  }
  function indexOf(app) {
    for (var i = 0; i < tiles.count; i++) if (tiles.get(i).app === app) return i
    return -1
  }
  function pin(app) {
    app = Model.normalizeId(app)
    if (!app) return "unknown"
    if (indexOf(app) < 0) { tiles.append({ app: app, size: "medium", cx: 0, cy: 0 }); repack(); changed() }
    return "ok"
  }
  function unpin(app) { var i = indexOf(app); if (i >= 0) { tiles.remove(i); repack(); changed() } }
  function resize(app) {
    var i = indexOf(app)
    if (i < 0) return
    tiles.setProperty(i, "size", Model.NEXT_SIZE[tiles.get(i).size]); repack(); changed()
  }
  function move(from, to) { if (from !== to && to >= 0 && to < tiles.count) { tiles.move(from, to, 1); repack(); changed() } }
  function repack() {
    var r = Model.pack(getTiles().map(function(t) { return t.size }), columns)
    for (var i = 0; i < tiles.count; i++) { tiles.setProperty(i, "cx", r.cells[i].x); tiles.setProperty(i, "cy", r.cells[i].y) }
    rows = r.rows
  }
  function goBack() {
    if (jumping) jumping = false
    else if (editing) { editing = false; selected = "" }
    else if (page > 0) pager.currentIndex = 0
    else return false
    return true
  }
  function goHome() { editing = false; jumping = false; selected = ""; pager.currentIndex = 0; start.contentY = 0 }
  function showApps() { pager.currentIndex = 1 }

  property int rows: 0
  property string selected: ""
  ListModel { id: tiles }

  Rectangle { anchors.fill: parent; anchors.bottomMargin: root.bottomInset; color: "black" }
  Rectangle {
    // Fades into the wallpaper behind the dock, which isn't ours to cover.
    anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
    height: root.bottomInset
    gradient: Gradient { GradientStop { position: 0; color: "black" } GradientStop { position: 1; color: "transparent" } }
    visible: height > 0
  }

  ListView {
    id: pager
    anchors.fill: parent
    anchors.bottomMargin: root.bottomInset
    orientation: ListView.Horizontal
    snapMode: ListView.SnapOneItem
    highlightRangeMode: ListView.StrictlyEnforceRange
    highlightMoveDuration: 260
    boundsBehavior: Flickable.StopAtBounds
    interactive: !root.editing && !root.jumping
    clip: true
    model: ObjectModel {
      // ================================================== start
      Flickable {
        id: start
        width: pager.width; height: pager.height
        contentHeight: grid.y + grid.height + footer.height + 14
        flickableDirection: Flickable.VerticalFlick
        clip: true

        MouseArea { anchors.fill: parent; onClicked: root.goBack() }

        Item {
          id: grid
          readonly property int gap: 6
          readonly property real unit: (width - (root.columns - 1) * gap) / root.columns
          x: root.sideMargin; y: root.topMargin
          width: start.width - 2 * root.sideMargin
          height: root.rows * (unit + gap)

          Repeater {
            model: tiles
            delegate: Item {
              id: cell
              required property int index
              required property string app
              required property string size
              required property int cx
              required property int cy
              readonly property var span: Model.SIZES[size]
              readonly property var known: root.appsById[app] || null
              readonly property bool isSelected: root.editing && root.selected === app
              property bool dragging: false
              property real dx: 0
              property real dy: 0
              readonly property real homeX: cx * (grid.unit + grid.gap)
              readonly property real homeY: cy * (grid.unit + grid.gap)

              objectName: "tile:" + app
              width: span[0] * grid.unit + (span[0] - 1) * grid.gap
              height: span[1] * grid.unit + (span[1] - 1) * grid.gap
              x: dragging ? dx : homeX
              y: dragging ? dy : homeY
              z: dragging ? 3 : isSelected ? 2 : 1
              opacity: root.editing && !isSelected ? 0.55 : 1
              scale: root.editing && !isSelected ? 0.93 : 1
              Behavior on x { enabled: !cell.dragging; NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }
              Behavior on y { enabled: !cell.dragging; NumberAnimation { duration: 180; easing.type: Easing.OutCubic } }
              Behavior on scale { NumberAnimation { duration: 150 } }
              Behavior on opacity { NumberAnimation { duration: 150 } }

              Tile {
                anchors.fill: parent
                appId: cell.app; size: cell.size
                name: cell.known ? cell.known.name : cell.app
                icon: cell.known ? cell.known.icon : ""
                missing: !cell.known && !Model.isLive(cell.app)
                accent: root.accent
                info: root.info; words: root.words; fontFamily: root.fontFamily
                note: Model.noteFor(root.info.appTiles, root.info.notifications, cell.app, cell.known ? cell.known.name : "")
                live: root.active && !root.editing && root.page === 0
                pressed: touch.pressed && !root.editing
              }

              MouseArea {
                id: touch
                anchors.fill: parent
                preventStealing: cell.isSelected
                property real grabX: 0
                property real grabY: 0
                property bool dragged: false   // so letting go isn't also a tap
                onPressed: function(m) { grabX = m.x; grabY = m.y; dragged = false }
                onPressAndHold: { root.editing = true; root.selected = cell.app }
                onClicked: {
                  if (dragged) return
                  if (root.editing) root.selected = root.selected === cell.app ? "" : cell.app
                  else if (cell.known) root.launch(cell.app)
                }
                onPositionChanged: function(m) {
                  if (!cell.isSelected) return
                  if (!cell.dragging && Math.abs(m.x - grabX) + Math.abs(m.y - grabY) < 14) return
                  var p = mapToItem(grid, m.x, m.y)
                  cell.dx = p.x - grabX; cell.dy = p.y - grabY
                  cell.dragging = true; dragged = true
                  root.dropAt(cell.index, p.x, p.y)
                }
                onReleased: cell.dragging = false
                onCanceled: cell.dragging = false
              }

              component Knob: Rectangle {
                property alias path: knobGlyph.path
                property alias turn: knobGlyph.rotation
                signal tapped()
                width: 34; height: 34; radius: 17
                color: "white"
                visible: cell.isSelected && !cell.dragging
                Glyph { id: knobGlyph; anchors.centerIn: parent; width: 22; height: 22; color: "black" }
                MouseArea { anchors.fill: parent; anchors.margins: -5; onClicked: parent.tapped() }
              }
              Knob {
                objectName: "unpin:" + cell.app
                x: parent.width - 22; y: -12
                path: Model.GLYPHS.close
                onTapped: { root.selected = ""; root.unpin(cell.app) }
              }
              Knob {
                objectName: "resize:" + cell.app
                x: parent.width - 22; y: parent.height - 22
                path: Model.GLYPHS.arrow
                turn: cell.size === "wide" ? 225 : cell.size === "medium" ? 0 : 45
                onTapped: root.resize(cell.app)
              }
            }
          }
        }

        Item {
          id: footer
          y: grid.y + grid.height
          width: parent.width
          height: root.editing ? 122 : 74

          Rectangle {
            objectName: "toApps"
            visible: !root.editing
            anchors { right: parent.right; rightMargin: 12; verticalCenter: parent.verticalCenter }
            width: 46; height: 46; radius: 23
            color: toApps.pressed ? "#44ffffff" : "transparent"
            border { color: "white"; width: 2 }
            Glyph { anchors.centerIn: parent; width: 26; height: 26; path: Model.GLYPHS.arrow }
            MouseArea { id: toApps; anchors.fill: parent; onClicked: root.showApps() }
          }

          // The accent colour, in edit mode.
          Grid {
            visible: root.editing
            anchors.centerIn: parent
            columns: 6; spacing: 8
            Repeater {
              model: Model.ACCENTS
              delegate: Rectangle {
                required property string modelData
                objectName: "accent:" + modelData
                width: Math.min(62, (footer.width - 60) / 6); height: 46
                color: modelData
                border { width: root.accent === modelData ? 3 : 0; color: "white" }
                MouseArea { anchors.fill: parent; onClicked: { root.accent = parent.modelData; root.changed() } }
              }
            }
          }
        }
      }

      // ================================================== all apps
      Item {
        width: pager.width; height: pager.height
        ListView {
          id: list
          objectName: "appList"
          anchors { fill: parent; leftMargin: 16; rightMargin: 12; topMargin: 6 }
          clip: true
          model: Model.listRows(root.apps)
          property string menuFor: ""
          delegate: Item {
            id: row
            required property var modelData
            required property int index
            readonly property bool isHeader: modelData.header !== ""
            readonly property bool menu: !isHeader && list.menuFor === modelData.id
            objectName: isHeader ? "header:" + modelData.header : "app:" + modelData.id
            width: ListView.view.width
            height: menu ? 116 : 60

            Rectangle {
              visible: row.isHeader
              width: 48; height: 48; y: 6
              color: "transparent"
              border { color: root.accent; width: 2 }
              Text {
                x: 7; anchors { bottom: parent.bottom; bottomMargin: 1 }
                text: row.modelData.header.toLowerCase()
                color: root.accent; font.family: root.fontFamily; font.pixelSize: 26
              }
            }
            Rectangle {
              visible: !row.isHeader
              width: 48; height: 48; y: 6
              color: root.accent
              Glyph { id: rowGlyph; anchors.centerIn: parent; width: 28; height: 28; path: Model.glyphFor(row.modelData.id) }
              Image {
                visible: !rowGlyph.visible
                anchors.centerIn: parent; width: 32; height: 32
                source: rowGlyph.visible ? "" : row.modelData.icon
                sourceSize: Qt.size(96, 96); asynchronous: true
              }
            }
            Text {
              visible: !row.isHeader
              x: 62; width: parent.width - 62; height: 60
              verticalAlignment: Text.AlignVCenter
              text: row.modelData.name; textFormat: Text.PlainText
              color: "white"; font.family: root.fontFamily; font.pixelSize: 23; font.weight: Font.Light
              elide: Text.ElideRight
            }
            MouseArea {
              width: parent.width; height: 60
              onClicked: {
                if (row.isHeader) root.jumping = true
                else if (list.menuFor !== "") list.menuFor = ""
                else root.launch(row.modelData.id)
              }
              onPressAndHold: if (!row.isHeader) list.menuFor = row.modelData.id
            }
            Rectangle {
              visible: row.menu
              y: 62; x: 62; width: parent.width - 62; height: 48
              color: "white"
              readonly property bool pinned: { tiles.count; return root.indexOf(row.modelData.id) >= 0 }
              Text {
                x: 14; anchors.verticalCenter: parent.verticalCenter
                text: parent.pinned ? root.words.unpin : root.words.pin
                color: "black"; font.family: root.fontFamily; font.pixelSize: 20
              }
              MouseArea {
                objectName: "pin:" + row.modelData.id
                anchors.fill: parent
                onClicked: {
                  var id = row.modelData.id
                  list.menuFor = ""
                  if (parent.pinned) root.unpin(id)
                  else { root.pin(id); pager.currentIndex = 0 }
                }
              }
            }
          }
        }
      }
    }
  }

  // The tile whose cell is under the finger gives its place to the dragged one.
  function dropAt(from, px, py) {
    var step = grid.unit + grid.gap, x = Math.floor(px / step), y = Math.floor(py / step)
    for (var i = 0; i < tiles.count; i++) {
      if (i === from) continue
      var t = tiles.get(i), s = Model.SIZES[t.size]
      if (x >= t.cx && x < t.cx + s[0] && y >= t.cy && y < t.cy + s[1]) { move(from, i); return }
    }
  }

  // ================================================== jump list
  Rectangle {
    objectName: "jumpList"
    anchors.fill: parent
    anchors.bottomMargin: root.bottomInset
    color: "#ee000000"
    visible: root.jumping
    MouseArea { anchors.fill: parent; onClicked: root.jumping = false }
    Grid {
      anchors.centerIn: parent
      columns: 4; spacing: 8
      Repeater {
        model: "#ABCDEFGHIJKLMNOPQRSTUVWXYZ".split("")
        delegate: Rectangle {
          id: letter
          required property string modelData
          readonly property int target: root.jumping ? list.model.findIndex(function(r) { return r.header === letter.modelData }) : -1
          objectName: "jump:" + modelData
          width: 88; height: Math.min(88, (root.height - root.bottomInset - 80) / 7)
          color: target >= 0 ? root.accent : "#1f1f1f"
          Text {
            x: 8; anchors { bottom: parent.bottom; bottomMargin: 2 }
            text: letter.modelData.toLowerCase()
            color: letter.target >= 0 ? "white" : "#666"
            font.family: root.fontFamily; font.pixelSize: 34
          }
          MouseArea {
            anchors.fill: parent
            enabled: letter.target >= 0
            onClicked: { list.positionViewAtIndex(letter.target, ListView.Beginning); root.jumping = false }
          }
        }
      }
    }
  }
}
