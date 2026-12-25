// SPDX-License-Identifier: MIT
pragma Singleton
import QtQuick

QtObject {
  readonly property color accent: system.accent
  readonly property color background: "black"
  readonly property color foreground: "white"
  readonly property color subtle: "#999999"
  readonly property color chrome: "#1f1f1f"
  readonly property color danger: "#E51400"
  readonly property int margin: 16
  readonly property string font: {
    var have = Qt.fontFamilies(), want = ["Selawik", "Segoe UI", "Open Sans", "Noto Sans"]
    for (var i = 0; i < want.length; i++) if (have.indexOf(want[i]) >= 0) return want[i]
    return Qt.application.font.family
  }
}
