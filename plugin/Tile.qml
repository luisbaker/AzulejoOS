// SPDX-License-Identifier: MIT
import QtQuick
import "Model.js" as Model

// One tile. Live content sits on a second face, and the tile flips between
// the two while `live`.
Item {
  id: tile

  property string appId: ""
  property string size: "medium"
  property string name: ""
  property string icon: ""
  property bool missing: false
  property color accent: "#0078D7"
  property var info: ({})       // MetroScreen's `info`
  property var words: ({})
  property string fontFamily: ""
  property var note: null       // { count, title, body }: live content for the badge and back
  property bool live: true
  property bool pressed: false
  property bool showBack: false

  readonly property bool small: size === "small"
  readonly property bool wide: size === "wide"
  readonly property var media: info.media || null
  readonly property var weather: info.weather || null
  readonly property bool hasBack: !small && !!note && !!(note.title || note.body)
  readonly property int pad: 9

  scale: pressed ? 0.95 : 1
  Behavior on scale { NumberAnimation { duration: 90 } }

  onHasBackChanged: if (!hasBack) showBack = false
  Timer {
    running: tile.live && tile.hasBack
    repeat: true
    interval: 4500 + Math.floor(Math.random() * 2500)
    onTriggered: tile.showBack = !tile.showBack
  }

  component Label: Text {
    color: "white"
    textFormat: Text.PlainText
    font.family: tile.fontFamily
    elide: Text.ElideRight
  }

  Flipable {
    id: flip
    anchors.fill: parent
    transform: Rotation {
      origin.x: flip.width / 2; origin.y: flip.height / 2
      axis { x: 1; y: 0; z: 0 }
      angle: tile.showBack ? 180 : 0
      Behavior on angle { NumberAnimation { duration: 450; easing.type: Easing.InOutQuad } }
    }

    front: Rectangle {
      anchors.fill: parent
      color: tile.accent
      clip: true

      // ---- clock and date
      Item {
        anchors.fill: parent
        visible: tile.appId === "live:clock"
        Label {
          x: tile.pad; anchors.verticalCenter: parent.verticalCenter
          anchors.verticalCenterOffset: tile.small ? 0 : -8
          text: Qt.formatTime(tile.info.now, "HH:mm")
          font.pixelSize: tile.wide ? 62 : tile.small ? 21 : 44
          font.weight: Font.Light
        }
        Label {
          visible: tile.wide
          anchors { right: parent.right; rightMargin: tile.pad; top: parent.top; topMargin: 4 }
          text: Qt.formatDate(tile.info.now, "d")
          font.pixelSize: 46; font.weight: Font.Light
        }
        Label {
          visible: !tile.small
          x: tile.pad; width: parent.width - 2 * tile.pad
          anchors { bottom: parent.bottom; bottomMargin: 7 }
          text: tile.info.now ? tile.info.now.toLocaleDateString(Qt.locale(), tile.wide ? "dddd, d MMMM" : "ddd d MMM") : ""
          font.pixelSize: 14
        }
      }

      // ---- battery
      Item {
        anchors.fill: parent
        visible: tile.appId === "live:battery"
        readonly property int level: tile.info.battery ? tile.info.battery.percent : -1
        Rectangle {
          anchors { left: parent.left; right: parent.right; bottom: parent.bottom }
          height: parent.height * Math.max(0, parent.level) / 100
          color: Qt.rgba(1, 1, 1, 0.16)
        }
        Label {
          x: tile.pad; anchors.verticalCenter: parent.verticalCenter
          anchors.verticalCenterOffset: tile.small ? 0 : -8
          text: parent.level < 0 ? "–" : parent.level + "%"
          font.pixelSize: tile.small ? 20 : 42; font.weight: Font.Light
        }
        Label {
          visible: !tile.small
          x: tile.pad; width: parent.width - 2 * tile.pad
          anchors { bottom: parent.bottom; bottomMargin: 7 }
          text: tile.info.battery && tile.info.battery.charging ? tile.words.charging : tile.words.battery
          font.pixelSize: 14
        }
      }

      // ---- weather
      Item {
        anchors.fill: parent
        visible: tile.appId === "live:weather"
        Label {
          x: tile.pad; anchors.verticalCenter: parent.verticalCenter
          anchors.verticalCenterOffset: tile.small ? 0 : -8
          text: tile.weather ? tile.weather.temperature + "°" : "–"
          font.pixelSize: tile.small ? 24 : 50; font.weight: Font.Light
        }
        Label {
          visible: !tile.small
          x: tile.pad; width: parent.width - 2 * tile.pad
          anchors { bottom: parent.bottom; bottomMargin: 7 }
          text: tile.weather ? tile.weather.text : tile.words.noWeather
          font.pixelSize: 14
        }
      }

      // ---- music: the cover fills the tile
      Image {
        id: cover
        anchors.fill: parent
        visible: tile.appId === "live:music" && status === Image.Ready
        source: tile.appId === "live:music" && tile.media ? tile.media.art : ""
        fillMode: Image.PreserveAspectCrop
        asynchronous: true
        sourceSize.width: 600
        Rectangle { anchors.fill: parent; color: Qt.rgba(0, 0, 0, 0.35) }
      }
      Column {
        visible: tile.appId === "live:music" && !tile.small && !!tile.media
        x: tile.pad; width: parent.width - 2 * tile.pad
        anchors { bottom: parent.bottom; bottomMargin: 7 }
        Label { width: parent.width; text: tile.media ? tile.media.title : ""; font.pixelSize: 20 }
        Label { width: parent.width; text: tile.media ? tile.media.artist : ""; font.pixelSize: 14; opacity: 0.85 }
      }

      // ---- an app, or music at rest
      Item {
        anchors.fill: parent
        visible: !Model.isLive(tile.appId) || (tile.appId === "live:music" && (!tile.media || tile.small))
        opacity: tile.missing ? 0.45 : 1
        readonly property real side: tile.small ? parent.width * 0.52 : Math.min(parent.width, parent.height) * 0.4
        Glyph {
          id: flat
          path: Model.glyphFor(tile.appId)
          width: parent.side; height: width
          anchors.centerIn: parent
          anchors.verticalCenterOffset: tile.small ? 0 : -7
        }
        Image {
          visible: !flat.visible
          source: flat.visible ? "" : tile.icon
          width: parent.side; height: width
          anchors.centerIn: parent
          anchors.verticalCenterOffset: tile.small ? 0 : -7
          sourceSize: Qt.size(192, 192)
          asynchronous: true
        }
        Label {
          visible: !tile.small
          x: tile.pad; width: parent.width - 2 * tile.pad - (badge.visible ? 26 : 0)
          anchors { bottom: parent.bottom; bottomMargin: 7 }
          text: tile.appId === "live:music" ? tile.words.nothing : tile.missing ? tile.words.missing : tile.name
          font.pixelSize: 14
        }
      }

      Label {
        id: badge
        visible: !!tile.note && tile.note.count > 0
        anchors { right: parent.right; bottom: parent.bottom; rightMargin: tile.small ? 5 : tile.pad; bottomMargin: tile.small ? 1 : 4 }
        text: !tile.note ? "" : tile.note.count > 99 ? "99+" : tile.note.count
        font.pixelSize: tile.small ? 14 : 20
        font.weight: Font.DemiBold
      }
    }

    back: Rectangle {
      anchors.fill: parent
      color: tile.accent
      clip: true
      Column {
        x: tile.pad; y: 7; width: parent.width - 2 * tile.pad
        Label { width: parent.width; text: tile.note ? tile.note.title : ""; font.pixelSize: 17; font.weight: Font.DemiBold }
        Label {
          width: parent.width
          text: tile.note ? tile.note.body : ""
          font.pixelSize: 14; wrapMode: Text.Wrap; maximumLineCount: 4
        }
      }
      Label { x: tile.pad; anchors { bottom: parent.bottom; bottomMargin: 7 } text: tile.name; font.pixelSize: 13; opacity: 0.85 }
    }
  }
}
