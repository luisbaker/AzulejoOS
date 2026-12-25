// SPDX-License-Identifier: MIT
import QtQuick
import Quickshell
import Quickshell.Hyprland
import Quickshell.Io
import Quickshell.Services.Mpris
import Quickshell.Services.UPower
import Quickshell.Wayland
import qs.services as OmarchyServices
import "Model.js" as Model

// AzulejoOS on the phone: MetroScreen on a layer surface, fed with the phone's
// own data. It takes the id omamobile.home, so what Omamobile already sends
// there (the home pill, Back, "add to home" in the drawer) reaches it.
Item {
  id: root

  // Injected by the host.
  property var shell: null
  property var manifest: null

  readonly property string pluginId: (manifest && manifest.id) || "omamobile.home"
  readonly property string home: Quickshell.env("HOME")
  readonly property var library: shell && shell.appLibrary ? shell.appLibrary : localLibrary.item
  readonly property bool appOnScreen: !!Hyprland.focusedWorkspace && Hyprland.focusedWorkspace.toplevels.values.length > 0

  Loader {
    id: localLibrary
    active: !!root.shell && !root.shell.appLibrary
    sourceComponent: Component { OmarchyServices.AppLibrary { } }
  }

  // ---------------------------------------------------------------- apps

  property var apps: []
  function refreshApps() {
    if (!library) return
    apps = library.sortedEntries("").filter(function(r) { return r && r.entry && r.entry.id }).map(function(r) {
      return { id: Model.normalizeId(r.entry.id), name: library.entryName(r.entry), icon: String(library.iconSource(r.entry.icon) || "") }
    })
    if (apps.length && firstRun) { firstRun = false; metro.setTiles(Model.defaults(apps.map(function(a) { return a.id }))); save() }
  }
  onLibraryChanged: refreshApps()
  Connections {
    target: root.library
    ignoreUnknownSignals: true
    function onAppsChanged() { Qt.callLater(root.refreshApps) }
  }
  Connections {
    target: DesktopEntries.applications
    function onValuesChanged() { Qt.callLater(root.refreshApps) }
  }

  function launch(id) {
    var entry = DesktopEntries.byId(id) || DesktopEntries.byId(id + ".desktop")
    if (entry && library && typeof library.beginLaunchFeedback === "function") library.beginLaunchFeedback(library.entryName(entry))
    Quickshell.execDetached(["omamobile-launch", "app", id])
  }

  // ---------------------------------------------------------------- the layout file

  readonly property string configDir: home + "/.config/azulejo"
  property bool firstRun: false
  property string lastWritten: ""
  Process { command: ["mkdir", "-p", root.configDir]; running: true; onExited: store.path = root.configDir + "/start.json" }
  FileView {
    id: store
    watchChanges: true
    atomicWrites: true
    printErrors: false
    onFileChanged: reload()
    onLoaded: {
      if (text() === root.lastWritten) return
      var data = Model.parse(text())
      // An unreadable file is left alone: nothing is saved over it until the
      // user changes a tile.
      if (!data) { console.warn("azulejo: can't read " + path); if (!metro.getTiles().length) metro.setTiles(Model.defaults(root.apps.map(function(a) { return a.id }))); return }
      metro.accent = data.accent
      metro.setTiles(data.tiles)
    }
    onLoadFailed: { root.firstRun = true; root.refreshApps() }
  }
  function save() { lastWritten = Model.serialize(metro.accent, metro.getTiles()); store.setText(lastWritten) }
  Timer { id: saveTimer; interval: 300; onTriggered: root.save() }

  // This phone's corrections: azulejo-shell copies device/<codename>/device.json here.
  property var device: Model.deviceShell("")
  FileView {
    path: decodeURIComponent(String(Qt.resolvedUrl("device.json")).replace(/^file:\/\//, ""))
    printErrors: false
    onLoaded: root.device = Model.deviceShell(text())
  }

  // ---------------------------------------------------------------- live data

  SystemClock { id: clock; precision: SystemClock.Minutes }

  readonly property var battery: {
    var b = UPower.displayDevice
    return b && b.isPresent ? { percent: Math.round(b.percentage * 100), charging: b.state === UPowerDeviceState.Charging } : null
  }
  readonly property var media: {
    var players = Mpris.players ? Mpris.players.values : [], p = null
    for (var i = 0; i < players.length; i++) if (players[i] && (!p || players[i].isPlaying)) p = players[i]
    return p && p.trackTitle ? { title: p.trackTitle, artist: p.trackArtist || "", art: p.trackArtUrl || "" } : null
  }

  // omamobile-weather's reading; dropped after 3 hours, as its lock screen does.
  property var weather: null
  FileView {
    id: weatherFile
    path: root.home + "/.local/state/omamobile/weather.json"
    printErrors: false
    onLoaded: {
      try {
        var w = JSON.parse(text())
        root.weather = Date.now() - w.at < 3 * 3600 * 1000 ? { temperature: Math.round(w.temperature), text: String(w.text || "") } : null
      } catch (e) { root.weather = null }
    }
    onLoadFailed: root.weather = null
  }

  // Unread notifications (newer than the shade's own mark) and the tiles
  // that apps set through the SDK, in one read.
  property var notifications: []
  property var appTiles: ({})
  Process {
    id: feed
    command: ["sh", "-c",
      "cat \"$1/omamobile/notifications-seen\" 2>/dev/null | head -n1; echo; echo --; "
      + "d=$1/omarchy/notifications; if [ -e \"$d/history.json\" ]; then set -- \"$1\" \"$d/live.json\" \"$d/history.json\"; "
      + "else set -- \"$1\" \"$d\"/*.json \"$d\"/history/*.json; fi; s=$1; shift; "
      + "for f; do [ -f \"$f\" ] && awk 1 \"$f\"; done; echo --; "
      + "for f in \"$s\"/azulejo/tiles/*.json; do [ -f \"$f\" ] && awk 1 \"$f\"; done; exit 0",
      "sh", root.home + "/.local/state"]
    stdout: StdioCollector {
      waitForEnd: true
      onStreamFinished: {
        var parts = text.split(/^--$/m)
        root.notifications = Model.notifications(parts[1], Number(String(parts[0]).trim()) || 0)
        root.appTiles = Model.appTiles(parts[2])
      }
    }
  }
  Timer {
    interval: 15000; repeat: true; triggeredOnStart: true
    running: metro.active
    onTriggered: { if (!feed.running) feed.running = true; weatherFile.reload() }
  }

  // ---------------------------------------------------------------- the host's calls

  function open(payload) { Qt.callLater(function() { if (root.shell && typeof root.shell.hide === "function") root.shell.hide(root.pluginId) }) }
  function close() { metro.editing = false }
  function goHome() { metro.goHome(); return "0" }
  function addApp(id) { return metro.pin(String(id || "")) }
  function page(n) { if (Number(n) > 0) metro.showApps(); else metro.goHome(); return String(n) }
  function state() { return JSON.stringify({ shell: "azulejo", page: metro.page, editing: metro.editing, apps: apps.length, tiles: metro.getTiles() }) }

  // Omamobile's Back gesture and dock, shared through its own two scripts.
  Loader {
    source: Qt.resolvedUrl("../omamobile.back/BackLinkClient.qml")
    onLoaded: {
      item.name = "azulejo"
      item.handler = function() { return metro.goBack() }
      item.active = Qt.binding(function() { return metro.active && metro.canGoBack })
    }
  }
  Loader { id: drawerLink; source: Qt.resolvedUrl("../omamobile.launcher/DrawerLinkClient.qml") }
  readonly property var drawer: drawerLink.item ? drawerLink.item.drawer : null

  PanelWindow {
    screen: Quickshell.screens.length > 0 ? Quickshell.screens[0] : null
    anchors { top: true; bottom: true; left: true; right: true }
    exclusionMode: ExclusionMode.Normal
    color: "transparent"
    WlrLayershell.namespace: "omamobile-home"
    WlrLayershell.layer: WlrLayer.Bottom
    WlrLayershell.keyboardFocus: WlrKeyboardFocus.None
    // The dock's strip belongs to the dock.
    mask: Region { item: touchArea }
    Item { id: touchArea; anchors.fill: parent; anchors.bottomMargin: metro.bottomInset }

    MetroScreen {
      id: metro
      anchors.fill: parent
      apps: root.apps
      columns: root.device.columns; sideMargin: root.device.sideMargin; topMargin: root.device.topMargin
      active: !root.appOnScreen && !(root.drawer && root.drawer.progress >= 1)
      bottomInset: root.drawer && root.drawer.dockHeight !== undefined ? (root.drawer.oskOpen ? 0 : root.drawer.dockHeight) : 88
      info: ({ now: clock.date, battery: root.battery, weather: root.weather, media: root.media,
               notifications: root.notifications, appTiles: root.appTiles })
      onLaunch: function(id) { root.launch(id) }
      onChanged: saveTimer.restart()
    }
  }
}
