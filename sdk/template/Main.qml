import QtQuick
import Azulejo

App {
  start: Component {
    Page {
      id: page
      appTitle: "a minha app"
      property int count: Number(storage.get("count", "0"))
      onCountChanged: { storage.set("count", String(count)); tile.update(count, "Contador", "Tocaste " + count + " vezes") }

      Pivot {
        anchors.fill: parent
        PivotItem {
          header: "olá"
          Column {
            x: Theme.margin; spacing: 16
            Label { text: "Tocaste " + page.count + " vezes"; font.pixelSize: 26 }
            MetroButton { objectName: "count"; text: "tocar"; filled: true; onTapped: page.count++ }
          }
        }
        PivotItem {
          header: "sobre"
          Label { x: Theme.margin; width: parent.width - 2 * x; wrapMode: Text.Wrap; text: "Fixa esta app no ecrã inicial e o tile mostra o contador." }
        }
      }
      appBar: AppBarButton { glyph: "delete"; text: "limpar"; onTapped: { page.count = 0; tile.clear() } }
    }
  }
}
