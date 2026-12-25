// SPDX-License-Identifier: MIT
import QtQuick
import "../plugin"
import "../plugin/Model.js" as Model

// The interface on a PC, with made-up data, at the Pixel 7 Pro's logical size.
Rectangle {
  id: win
  width: 480; height: 1040; color: "black"
  property alias metro: metro
  property var launched: []
  property int saves: 0
  property int unread: 3
  function seed() { metro.setTiles(Model.defaults(Object.keys(names))) }
  readonly property var names: ({ "org.omamobile.Phone": "Telefone", "org.omamobile.Messages": "Mensagens", "org.omamobile.Contacts": "Contactos",
    "omacam": "Câmara", "org.gnome.Loupe": "Fotografias", "org.gnome.Maps": "Mapas", "org.omamobile.Settings": "Definições",
    "org.gnome.Nautilus": "Ficheiros", "chromium": "Internet", "azulejo.notas": "Notas", "agua": "Água", "calc": "Calculadora", "2048": "2048" })
  Rectangle {
    width: parent.width; height: 44; color: "black"; z: 2
    Text { x: 24; anchors.verticalCenter: parent.verticalCenter; color: "white"; text: "14:42"; font.family: metro.fontFamily; font.pixelSize: 15 }
    Text { anchors { right: parent.right; rightMargin: 24; verticalCenter: parent.verticalCenter } color: "white"; text: "78%"; font.family: metro.fontFamily; font.pixelSize: 15 }
  }
  MetroScreen {
    id: metro
    objectName: "metro"
    y: 44; width: parent.width; height: parent.height - 44
    apps: Object.keys(win.names).map(function(id) { return { id: id, name: win.names[id], icon: "" } })
    info: ({ now: new Date(2026, 11, 25, 14, 42), battery: { percent: 78, charging: true }, weather: { temperature: 12, text: "Céu limpo" },
             media: { title: "Título da música", artist: "Artista", art: "" },
             notifications: win.unread ? [{ app: "Mensagens", at: 3, summary: "Ana (exemplo)", body: "Já viste o telemóvel novo? Tem live tiles!" }, { app: "Mensagens", at: 2, summary: "Rui", body: "Ok" }, { app: "Telefone", at: 1, summary: "Chamada perdida", body: "Mãe" }] : [],
             appTiles: { "azulejo.notas": { count: 2, title: "Compras", body: "Leite, pão, café" } } })
    onLaunch: function(id) { win.launched = win.launched.concat([id]) }
    onChanged: win.saves++
  }
}
