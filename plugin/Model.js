// SPDX-License-Identifier: MIT
// Pure logic: the tile layout, its file format, and the app list.
.pragma library

var COLUMNS = 6
var SIZES = { small: [1, 1], medium: [2, 2], wide: [4, 2] }
var NEXT_SIZE = { small: "medium", medium: "wide", wide: "small" }
var ACCENTS = ["#0078D7", "#1BA1E2", "#00ABA9", "#008A00", "#60A917", "#E3A21A",
               "#FA6800", "#E51400", "#D80073", "#AA00FF", "#6A00FF", "#647687"]

// First run: the first installed app of each row. "live:" tiles need no app.
var DEFAULTS = [
  [["azulejo.telefone", "org.omamobile.Phone"], "medium"],
  [["azulejo.mensagens", "org.omamobile.Messages"], "medium"],
  [["org.omamobile.Contacts"], "medium"],
  [["live:clock"], "wide"],
  [["omacam", "org.gnome.Snapshot"], "medium"],
  [["live:weather"], "medium"],
  [["org.gnome.Loupe"], "small"],
  [["org.gnome.Maps"], "small"],
  [["org.omamobile.Settings"], "small"],
  [["org.gnome.Nautilus"], "small"],
  [["live:battery"], "medium"],
  [["chromium", "firefox", "brave-browser"], "medium"],
  [["live:music"], "wide"],
  [["azulejo.notas"], "medium"]
]

function normalizeId(id) { return String(id || "").replace(/\.desktop$/, "") }
function isLive(id) { return String(id).indexOf("live:") === 0 }

function defaults(appIds) {
  var have = {}
  ;(appIds || []).forEach(function(id) { have[normalizeId(id)] = true })
  var out = []
  DEFAULTS.forEach(function(row) {
    for (var i = 0; i < row[0].length; i++) {
      if (isLive(row[0][i]) || have[row[0][i]]) { out.push({ app: row[0][i], size: row[1] }); return }
    }
  })
  return out
}

// Null for anything that isn't a layout; bad or repeated tiles are dropped.
function parse(text) {
  var data = null
  try { data = JSON.parse(text) } catch (e) { return null }
  if (!data || !Array.isArray(data.tiles)) return null
  var seen = {}, tiles = []
  data.tiles.forEach(function(t) {
    if (!t || typeof t.app !== "string") return
    var app = normalizeId(t.app)
    if (!app || seen[app]) return
    seen[app] = true
    tiles.push({ app: app, size: SIZES.hasOwnProperty(t.size) ? t.size : "medium" })
  })
  var accent = /^#[0-9a-fA-F]{6}$/.test(data.accent) ? data.accent : ACCENTS[0]
  return { accent: accent, tiles: tiles }
}

function serialize(accent, tiles) {
  return JSON.stringify({ version: 1, accent: accent, tiles: tiles }, null, 2) + "\n"
}

// First-fit packing in order. Returns { cells: [{x,y,w,h}], rows }.
function pack(sizes, columns) {
  columns = Math.max(4, columns || COLUMNS)
  var used = {}, cells = [], rows = 0
  function free(x, y, w, h) {
    for (var j = y; j < y + h; j++)
      for (var i = x; i < x + w; i++)
        if (used[i + "," + j]) return false
    return true
  }
  sizes.forEach(function(size) {
    var s = SIZES[size] || SIZES.medium, w = s[0], h = s[1]
    for (var y = 0; ; y++) {
      for (var x = 0; x + w <= columns; x++) {
        if (!free(x, y, w, h)) continue
        for (var j = y; j < y + h; j++) for (var i = x; i < x + w; i++) used[i + "," + j] = true
        cells.push({ x: x, y: y, w: w, h: h })
        rows = Math.max(rows, y + h)
        return
      }
    }
  })
  return { cells: cells, rows: rows }
}

// "Água" files under A; digits and symbols under "#".
function letterOf(name) {
  var c = String(name || "").trim().normalize("NFD").charAt(0).toUpperCase()
  return c >= "A" && c <= "Z" ? c : "#"
}

function plain(name) { return String(name).normalize("NFD").replace(/[\u0300-\u036f]/g, "").toLowerCase() }

// Rows for the app list: [{ header, id, name, icon }].
function listRows(apps) {
  var sorted = (apps || []).slice().sort(function(a, b) {
    var la = letterOf(a.name), lb = letterOf(b.name)
    if (la !== lb) return la === "#" ? -1 : lb === "#" ? 1 : la < lb ? -1 : 1
    var na = plain(a.name), nb = plain(b.name)
    return na < nb ? -1 : na > nb ? 1 : 0
  })
  var rows = [], last = ""
  sorted.forEach(function(a) {
    var l = letterOf(a.name)
    if (l !== last) { rows.push({ header: l, id: "", name: "", icon: "" }); last = l }
    rows.push({ header: "", id: a.id, name: a.name, icon: a.icon || "" })
  })
  return rows
}

// Omarchy's notification files, one JSON value per line: a 4.0 file
// ({app, summary, body, timestamp in ms}) or a 4.5 array (ts in seconds).
function notifications(raw, seenMs) {
  var out = [], keys = {}
  String(raw || "").split("\n").forEach(function(line) {
    var v = null
    try { v = JSON.parse(line) } catch (e) { return }
    if (!v || typeof v !== "object") return
    ;(Array.isArray(v) ? v : [v]).forEach(function(n) {
      if (!n || typeof n !== "object") return
      var at = Number(n.timestamp) || (Number(n.ts) || 0) * 1000
      var key = n.key ? String(n.key) : at + "-" + (n.originalId || n.id || 0)
      if (keys[key] || !(at > seenMs)) return
      keys[key] = true
      out.push({ app: String(n.app || ""), at: at, summary: String(n.summary || ""),
                 body: String(n.body || "").replace(/<[^>]*>/g, "").replace(/\s+/g, " ").trim() })
    })
  })
  return out.sort(function(a, b) { return b.at - a.at })
}

// Our apps whose notifications the base's agent sends under its own names.
var SENDERS = { "azulejo.telefone": ["phone", "org.omamobile.phone"], "azulejo.mensagens": ["messages", "org.omamobile.messages"] }

function notificationsFor(list, id, name) {
  var tail = normalizeId(id).split(".").pop().toLowerCase(), n = String(name || "").toLowerCase()
  return (list || []).filter(function(x) {
    var a = normalizeId(x.app).toLowerCase()
    return a !== "" && (a === n || a === tail || a === normalizeId(id).toLowerCase() || (SENDERS[id] || []).indexOf(a) >= 0)
  })
}

// What an app's tile shows: what the app itself set through the SDK
// (`appTiles`, by id), else its unread notifications. Null for nothing.
function noteFor(appTiles, list, id, name) {
  var own = (appTiles || {})[id]
  if (own) return own
  var mine = notificationsFor(list, id, name)
  return mine.length ? { count: mine.length, title: mine[0].summary, body: mine[0].body } : null
}

// The SDK's tile files, one JSON object per line: { id, count, title, body }.
function appTiles(raw) {
  var out = {}
  String(raw || "").split("\n").forEach(function(line) {
    var v = null
    try { v = JSON.parse(line) } catch (e) { return }
    if (!v || typeof v !== "object" || typeof v.id !== "string") return
    out[v.id] = { count: Math.max(0, Math.floor(Number(v.count) || 0)),
                  title: String(v.title || "").slice(0, 200), body: String(v.body || "").slice(0, 500) }
  })
  return out
}

// device/<codename>/device.json's "shell" part, with anything odd left out.
function deviceShell(text) {
  var d = {}
  try { d = JSON.parse(text).shell || {} } catch (e) { }
  function num(v, low, high, fallback) { return typeof v === "number" && v >= low && v <= high ? v : fallback }
  return { columns: Math.floor(num(d.columns, 4, 12, COLUMNS)), sideMargin: num(d.sideMargin, 0, 80, 10), topMargin: num(d.topMargin, 0, 120, 10) }
}

var WORDS = {
  pt: { apps: "aplicações", pin: "fixar no ecrã", unpin: "desafixar", battery: "Bateria", charging: "a carregar",
        weather: "Meteorologia", noWeather: "Sem dados", music: "Música", nothing: "Nada a tocar", missing: "Não instalada" },
  fr: { apps: "applications", pin: "épingler", unpin: "détacher", battery: "Batterie", charging: "en charge",
        weather: "Météo", noWeather: "Pas de données", music: "Musique", nothing: "Aucune lecture", missing: "Non installée" },
  en: { apps: "apps", pin: "pin to start", unpin: "unpin", battery: "Battery", charging: "charging",
        weather: "Weather", noWeather: "No data", music: "Music", nothing: "Nothing playing", missing: "Not installed" }
}
function words(locale) { return WORDS[String(locale).slice(0, 2)] || WORDS.en }

// Flat white glyphs (Material Icons, Apache-2.0), 24x24.
var GLYPHS = {
  note: "M19 3H5v18h9l5-5V3zM7 7h10v2H7V7zm0 4h10v2H7v-2zm0 4h5v2H7v-2z",
  phone: "M6.62 10.79c1.44 2.83 3.76 5.14 6.59 6.59l2.2-2.2c.27-.27.67-.36 1.02-.24 1.12.37 2.33.57 3.57.57.55 0 1 .45 1 1V20c0 .55-.45 1-1 1-9.39 0-17-7.61-17-17 0-.55.45-1 1-1h3.5c.55 0 1 .45 1 1 0 1.25.2 2.45.57 3.57.11.35.03.74-.25 1.02l-2.2 2.2z",
  message: "M20 2H4c-1.1 0-1.99.9-1.99 2L2 22l4-4h14c1.1 0 2-.9 2-2V4c0-1.1-.9-2-2-2z",
  people: "M12 12c2.21 0 4-1.79 4-4s-1.79-4-4-4-4 1.79-4 4 1.79 4 4 4zm0 2c-2.67 0-8 1.34-8 4v2h16v-2c0-2.66-5.33-4-8-4z",
  camera: "M9 2L7.17 4H4c-1.1 0-2 .9-2 2v12c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V6c0-1.1-.9-2-2-2h-3.17L15 2H9zm3 15c-2.76 0-5-2.24-5-5s2.24-5 5-5 5 2.24 5 5-2.24 5-5 5z",
  photo: "M21 19V5c0-1.1-.9-2-2-2H5c-1.1 0-2 .9-2 2v14c0 1.1.9 2 2 2h14c1.1 0 2-.9 2-2zM8.5 13.5l2.5 3.01L14.5 12l4.5 6H5l3.5-4.5z",
  music: "M12 3v10.55c-.59-.34-1.27-.55-2-.55-2.21 0-4 1.79-4 4s1.79 4 4 4 4-1.79 4-4V7h4V3h-6z",
  settings: "M19.14 12.94c.04-.3.06-.61.06-.94 0-.32-.02-.64-.07-.94l2.03-1.58c.18-.14.23-.41.12-.61l-1.92-3.32c-.12-.22-.37-.29-.59-.22l-2.39.96c-.5-.38-1.03-.7-1.62-.94l-.36-2.54c-.04-.24-.24-.41-.48-.41h-3.84c-.24 0-.43.17-.47.41l-.36 2.54c-.59.24-1.13.57-1.62.94l-2.39-.96c-.22-.08-.47 0-.59.22L2.74 8.87c-.12.21-.08.47.12.61l2.03 1.58c-.05.3-.09.63-.09.94s.02.64.07.94l-2.03 1.58c-.18.14-.23.41-.12.61l1.92 3.32c.12.22.37.29.59.22l2.39-.96c.5.38 1.03.7 1.62.94l.36 2.54c.05.24.24.41.48.41h3.84c.24 0 .44-.17.47-.41l.36-2.54c.59-.24 1.13-.56 1.62-.94l2.39.96c.22.08.47 0 .59-.22l1.92-3.32c.12-.22.07-.47-.12-.61l-2.01-1.58zM12 15.6c-1.98 0-3.6-1.62-3.6-3.6s1.62-3.6 3.6-3.6 3.6 1.62 3.6 3.6-1.62 3.6-3.6 3.6z",
  globe: "M12 2C6.48 2 2 6.48 2 12s4.48 10 10 10 10-4.48 10-10S17.52 2 12 2zm-1 17.93c-3.95-.49-7-3.85-7-7.93 0-.62.08-1.21.21-1.79L9 15v1c0 1.1.9 2 2 2v1.93zm6.9-2.54c-.26-.81-1-1.39-1.9-1.39h-1v-3c0-.55-.45-1-1-1H8v-2h2c.55 0 1-.45 1-1V7h2c1.1 0 2-.9 2-2v-.41c2.93 1.19 5 4.06 5 7.41 0 2.08-.8 3.97-2.1 5.39z",
  map: "M12 2C8.13 2 5 5.13 5 9c0 5.25 7 13 7 13s7-7.75 7-13c0-3.87-3.13-7-7-7zm0 9.5c-1.38 0-2.5-1.12-2.5-2.5s1.12-2.5 2.5-2.5 2.5 1.12 2.5 2.5-1.12 2.5-2.5 2.5z",
  folder: "M10 4H4c-1.1 0-1.99.9-1.99 2L2 18c0 1.1.9 2 2 2h16c1.1 0 2-.9 2-2V8c0-1.1-.9-2-2-2h-8l-2-2z",
  arrow: "M12 4l-1.41 1.41L16.17 11H4v2h12.17l-5.58 5.59L12 20l8-8z",
  close: "M19 6.41L17.59 5 12 10.59 6.41 5 5 6.41 10.59 12 5 17.59 6.41 19 12 13.41 17.59 19 19 17.59 13.41 12z"
}
var APP_GLYPHS = {
  "azulejo.telefone": "phone", "azulejo.mensagens": "message", "azulejo.notas": "note",
  "org.omamobile.Phone": "phone", "org.omamobile.Messages": "message", "org.omamobile.Contacts": "people",
  "omacam": "camera", "org.gnome.Snapshot": "camera", "org.gnome.Loupe": "photo", "org.gnome.Maps": "map",
  "org.omamobile.Settings": "settings", "org.gnome.Nautilus": "folder",
  "chromium": "globe", "firefox": "globe", "brave-browser": "globe", "live:music": "music"
}
function glyphFor(id) { return GLYPHS[APP_GLYPHS[id]] || "" }
