// SPDX-License-Identifier: MIT
import QtQuick
import QtQuick.Shapes

Item {
  id: glyph
  property string path: ""
  property color color: "white"
  visible: path !== ""
  Shape {
    width: 24; height: 24
    scale: glyph.width / 24
    transformOrigin: Item.TopLeft
    preferredRendererType: Shape.CurveRenderer
    ShapePath { fillColor: glyph.color; strokeWidth: -1; fillRule: ShapePath.WindingFill; PathSvg { path: glyph.path } }
  }
}
