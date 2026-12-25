// SPDX-License-Identifier: MIT
import QtQuick
import "glyphs.js" as Glyphs

// An icon by name: Glyph { name: "phone" }
PathGlyph {
  property string name: ""
  width: 24; height: 24
  path: Glyphs.GLYPHS[name] || ""
}
