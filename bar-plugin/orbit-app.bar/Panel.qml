import QtQuick
import QtQuick.Controls
import Quickshell
import Quickshell.Io
import qs.Commons
import qs.Commons as Commons
import qs.Ui

// Orbit in the bar. Everything shown comes from `orbit-app --status`, which prints one JSON
// object: what the open app knows, or, when it is closed, what the rack's head answers.
Panel {
  id: root
  moduleName: "orbit-app.bar"
  ipcTarget: "orbit-app.bar"
  manageIpc: false

  readonly property color foreground: bar ? bar.foreground : Commons.Color.foreground
  readonly property color urgent: bar ? bar.urgent : Commons.Color.urgent
  readonly property color dim: Qt.darker(foreground, 1.55)
  readonly property string fontFamily: bar ? bar.fontFamily : Style.font.family
  // The Orbit in your home (the one updates replace) before any other of that name on the path:
  // an older package's copy in /usr/bin would otherwise be the one the bar starts.
  function orbit(args) {
    return ["sh", "-c", 'b="$HOME/.local/bin/orbit-app"; [ -x "$b" ] || b=orbit-app; exec "$b" "$@"', "orbit-app"].concat(args)
  }

  // The last answer; empty lists until the first one arrives.
  property var status: ({ set_up: true, reachable: false, headline: "Looking at the rack…", model: "", ready: false, loading: false, serving: 0, writing: 0, answering: 0, sparks: [], others: [] })
  readonly property bool running: String(status.model || "") !== ""
  property string armed: ""
  property string hovered: ""
  property string lastAction: ""

  // Text from the rack is data, never markup: every Text below is PlainText,
  // and lengths are capped before display.
  function clip(text, max) {
    var s = String(text === undefined || text === null ? "" : text)
    return s.length > max ? s.substring(0, max - 1) + "…" : s
  }

  function refresh() {
    if (!statusProc.running) statusProc.running = true
  }

  // The app's window on one of its views (the app that runs shows it; else it opens).
  function show(view) {
    Quickshell.execDetached(orbit(["--open", String(view)]))
    root.close()
  }

  // A first click arms Stop; a second one within a few seconds stops the model (Vade's own stop).
  function stop() {
    if (root.armed !== "stop") {
      root.armed = "stop"
      disarm.restart()
      return
    }
    root.armed = ""
    Quickshell.execDetached(orbit(["--stop"]))
    root.lastAction = "Stopping the model…"
    clearAction.restart()
    refreshSoon.restart()
  }

  // Restart and power off for a device, on the second click (the first arms it, as Stop does).
  function power(address, action) {
    if (!/^[0-9.]{7,15}$/.test(String(address))) return
    var key = address + ":" + action
    if (root.armed !== key) {
      root.armed = key
      disarm.restart()
      return
    }
    root.armed = ""
    Quickshell.execDetached(orbit(["--power", String(address), String(action)]))
    root.lastAction = (action === "off" ? "Powering off " : "Restarting ") + address + "…"
    clearAction.restart()
    refreshSoon.restart()
  }

  // A terminal on the device, and its own page in the app.
  function shell(address) {
    if (!/^[0-9.]{7,15}$/.test(String(address))) return
    Quickshell.execDetached(orbit(["--shell", String(address)]))
    root.close()
  }
  function openDevice(address) {
    if (!/^[0-9.]{7,15}$/.test(String(address))) return
    Quickshell.execDetached(orbit(["--open", "device", String(address)]))
    root.close()
  }
  // The head waits for its disk password: a terminal at its unlock door.
  function unlock() {
    Quickshell.execDetached(orbit(["--unlock"]))
    root.close()
  }

  Timer { id: disarm; interval: 4000; onTriggered: root.armed = "" }
  Timer { id: clearAction; interval: 15000; onTriggered: root.lastAction = "" }

  Process {
    id: statusProc
    command: root.orbit(["--status"])
    stdout: StdioCollector {
      waitForEnd: true
      onStreamFinished: {
        var raw = String(text || "")
        if (raw.length === 0 || raw.length > 200000) return
        try {
          var parsed = JSON.parse(raw)
          if (parsed && typeof parsed === "object") root.status = parsed
        } catch (e) {
          root.status = { set_up: true, reachable: false, headline: "Orbit gave no answer", model: "", ready: false, loading: false, serving: 0, writing: 0, sparks: [], others: [] }
        }
      }
    }
  }

  Timer {
    interval: Math.max(2, Number(root.setting("refreshIntervalSec", 3))) * 1000
    running: true
    repeat: true
    triggeredOnStart: true
    onTriggered: root.refresh()
  }

  Timer { id: refreshSoon; interval: 2500; onTriggered: root.refresh() }

  // What the model is doing right now: the speed of the app's own chat when it is known,
  // else that it is answering (the engine tells how many requests, not how fast).
  readonly property string doing: {
    var n = Number(status.writing), a = Number(status.answering)
    if (n > 0.5) return (n >= 100 ? n.toFixed(0) : n.toFixed(1)) + " tok/s"
    if (a > 1) return "answering " + a + " requests"
    return a > 0 ? "answering" : ""
  }

  ShellIpc {
    target: root.ipcTarget
    function open(): void { root.open() }
    function close(): void { root.close() }
    function show(): void { root.open() }
    function hide(): void { root.close() }
    function toggle(): void { root.toggle() }
    function refresh(): string { root.refresh(); return "ok" }
  }

  implicitWidth: button.implicitWidth
  implicitHeight: button.implicitHeight

  BarIconButton {
    id: button
    anchors.fill: parent
    bar: root.bar
    active: root.status.set_up === true && root.status.reachable === false && root.status.headline !== "Looking at the rack…"
    tooltipText: "Orbit: " + root.clip(root.status.headline, 60) + (root.doing !== "" ? "  ·  " + root.doing : "")
    iconComponent: Component {
      Item {
        OrbitIcon {
          x: (parent.width - width) / 2
          y: (parent.height - height) / 2
          iconSize: button.canvasSize + 2
          color: button.active ? root.urgent : root.barForeground
          reachable: root.status.reachable === true
          serving: root.status.ready === true
          writing: root.doing !== ""
        }
      }
    }
    onPressed: function(buttonCode) {
      if (buttonCode === Qt.RightButton) root.show("rack")
      else if (buttonCode === Qt.MiddleButton) root.refresh()
      else root.toggle()
    }
  }

  // What the hero says under the name: the state in a few words.
  readonly property string summary: {
    if (root.lastAction !== "") return root.lastAction
    if (String(status.locked || "") !== "") return "Waiting for its disk password"
    if (status.reachable !== true) return root.clip(status.headline, 60)
    if (status.loading === true) return "Loading…"
    if (status.ready === true) {
      var n = Number(status.serving)
      return "Ready" + (n > 0 ? " on " + n + (n === 1 ? " Spark" : " Sparks") : "") + (root.doing !== "" ? "  ·  " + root.doing : "")
    }
    if (root.running) return root.clip(status.headline, 60)
    return status.set_up === false ? "Not set up yet" : "Nothing running"
  }

  // Every device in one list: the Sparks first, then the rest of the rack.
  readonly property var devices: {
    var out = []
    var sparks = (status.sparks || []).slice(0, 16)
    for (var i = 0; i < sparks.length; i++) {
      var s = sparks[i]
      var word = s.state === "serving" ? "serving" : (s.state === "loading" ? "loading" : (s.state === "away" ? "away" : "idle"))
      out.push({ name: s.name, address: String(s.address || ""), kind: "spark", state: String(s.state || ""), detail: [word, String(s.fact || "")].filter(function(x) { return x !== "" }).join("  ·  "), can_power: s.can_power === true })
    }
    var others = (status.others || []).slice(0, 8)
    for (var j = 0; j < others.length; j++) {
      var o = others[j]
      out.push({ name: o.name, address: String(o.address || ""), kind: String(o.kind || ""), state: String(o.state || ""), detail: [String(o.kind || ""), o.state === "away" ? "away" : ""].filter(function(x) { return x !== "" }).join("  ·  "), can_power: o.can_power === true })
    }
    return out
  }
  readonly property bool hasWall: status.wall !== undefined && status.wall !== null
  readonly property bool showFigures: status.reachable === true && (root.hasWall || Number(status.memory_total) > 0)

  // A device: a status dot, its symbol, its name over a quieter line; its buttons show under the pointer.
  component DeviceRow: CursorSurface {
    id: row
    property var device: ({})
    readonly property string key: "dev:" + String(device.name || "")
    readonly property bool away: device.state === "away"
    readonly property bool armedHere: root.armed.indexOf(String(device.address || "") + ":") === 0
    readonly property bool showActions: (root.hovered === key || armedHere) && !away && String(device.address || "") !== ""

    width: parent ? parent.width : 0
    implicitHeight: Math.max(labels.implicitHeight, Style.space(22)) + Style.spacing.rowPaddingX
    hasCursor: root.hovered === key
    foreground: root.foreground

    MouseArea {
      anchors.fill: parent
      hoverEnabled: true
      cursorShape: Qt.PointingHandCursor
      onEntered: root.hovered = row.key
      onExited: if (root.hovered === row.key) root.hovered = ""
      onClicked: root.openDevice(row.device.address)
    }

    Rectangle {
      id: dot
      width: Style.space(6); height: width; radius: width / 2
      anchors.left: parent.left
      anchors.leftMargin: Style.space(10)
      anchors.verticalCenter: parent.verticalCenter
      color: row.away ? root.urgent : (row.device.state === "serving" || row.device.state === "loading" || row.device.state === "here" ? root.foreground : "transparent")
      opacity: row.device.state === "serving" || row.away ? 1.0 : 0.55
      border.width: row.device.state === "" ? 1 : 0
      border.color: root.dim
    }

    Text {
      id: glyph
      textFormat: Text.PlainText
      text: row.device.kind === "spark" ? "󰍛" : (row.device.kind === "storage" ? "󰋊" : (row.device.kind === "switch" ? "󰈀" : "󰒋"))
      color: row.away ? root.dim : root.foreground
      font.family: root.fontFamily
      font.pixelSize: Style.font.icon
      anchors.left: dot.right
      anchors.leftMargin: Style.space(10)
      anchors.verticalCenter: parent.verticalCenter
    }

    Column {
      id: labels
      anchors.left: glyph.right
      anchors.leftMargin: Style.space(10)
      anchors.right: actions.left
      anchors.rightMargin: Style.space(6)
      anchors.verticalCenter: parent.verticalCenter
      spacing: Style.space(1)
      Text {
        textFormat: Text.PlainText
        width: parent.width
        text: root.clip(row.device.name, 44)
        color: row.away ? root.dim : root.foreground
        font.family: root.fontFamily
        font.pixelSize: Style.font.body
        elide: Text.ElideRight
      }
      Text {
        textFormat: Text.PlainText
        width: parent.width
        visible: text !== ""
        text: root.clip(row.device.detail, 64)
        color: row.away ? root.urgent : root.dim
        font.family: root.fontFamily
        font.pixelSize: Style.font.caption
        elide: Text.ElideRight
      }
    }

    Row {
      id: actions
      visible: row.showActions
      anchors.right: parent.right
      anchors.rightMargin: Style.space(6)
      anchors.verticalCenter: parent.verticalCenter
      spacing: Style.space(2)

      PanelActionButton {
        iconText: "󰆍"
        tooltipText: "Terminal"
        foreground: root.foreground
        fontFamily: root.fontFamily
        onHovered: function(on) { if (on) root.hovered = row.key }
        onClicked: root.shell(row.device.address)
      }
      PanelActionButton {
        visible: row.device.can_power === true
        iconText: "󰜉"
        tooltipText: root.armed === row.device.address + ":restart" ? "Click again to restart" : "Restart"
        foreground: root.armed === row.device.address + ":restart" ? root.urgent : root.foreground
        fontFamily: root.fontFamily
        onHovered: function(on) { if (on) root.hovered = row.key }
        onClicked: root.power(row.device.address, "restart")
      }
      PanelActionButton {
        visible: row.device.can_power === true
        iconText: "󰐥"
        tooltipText: root.armed === row.device.address + ":off" ? "Click again to power off" : "Power off"
        foreground: root.armed === row.device.address + ":off" ? root.urgent : root.foreground
        fontFamily: root.fontFamily
        onHovered: function(on) { if (on) root.hovered = row.key }
        onClicked: root.power(row.device.address, "off")
      }
    }
  }

  // A plain row that does one thing when clicked (start a model, unlock the head).
  component ActionRow: CursorSurface {
    id: action
    property string key: ""
    property string glyph: ""
    property string name: ""
    property string detail: ""
    property bool urgent: false
    signal activated()

    width: parent ? parent.width : 0
    implicitHeight: actionLabels.implicitHeight + Style.spacing.rowPaddingX
    hasCursor: root.hovered === key
    foreground: root.foreground

    MouseArea {
      anchors.fill: parent
      hoverEnabled: true
      cursorShape: Qt.PointingHandCursor
      onEntered: root.hovered = action.key
      onExited: if (root.hovered === action.key) root.hovered = ""
      onClicked: action.activated()
    }
    Text {
      id: actionGlyph
      textFormat: Text.PlainText
      text: action.glyph
      color: action.urgent ? root.urgent : root.foreground
      font.family: root.fontFamily
      font.pixelSize: Style.font.icon
      anchors.left: parent.left
      anchors.leftMargin: Style.space(10)
      anchors.verticalCenter: parent.verticalCenter
    }
    Column {
      id: actionLabels
      anchors.left: actionGlyph.right
      anchors.leftMargin: Style.space(10)
      anchors.right: parent.right
      anchors.rightMargin: Style.space(10)
      anchors.verticalCenter: parent.verticalCenter
      spacing: Style.space(1)
      Text {
        textFormat: Text.PlainText
        width: parent.width
        text: action.name
        color: action.urgent ? root.urgent : root.foreground
        font.family: root.fontFamily
        font.pixelSize: Style.font.body
        elide: Text.ElideRight
      }
      Text {
        textFormat: Text.PlainText
        width: parent.width
        visible: text !== ""
        text: action.detail
        color: root.dim
        font.family: root.fontFamily
        font.pixelSize: Style.font.caption
        elide: Text.ElideRight
      }
    }
  }

  // One figure: a quiet label, the number, and what it is.
  component Figure: CursorSurface {
    id: figure
    property string key: ""
    property string label: ""
    property string value: ""
    property string detail: ""
    signal activated()
    implicitHeight: figureColumn.implicitHeight + Style.spacing.rowPaddingX
    hasCursor: root.hovered === key
    foreground: root.foreground

    MouseArea {
      anchors.fill: parent
      hoverEnabled: true
      cursorShape: Qt.PointingHandCursor
      onEntered: root.hovered = figure.key
      onExited: if (root.hovered === figure.key) root.hovered = ""
      onClicked: figure.activated()
    }
    Column {
      id: figureColumn
      anchors.left: parent.left
      anchors.right: parent.right
      anchors.leftMargin: Style.space(10)
      anchors.verticalCenter: parent.verticalCenter
      spacing: Style.space(1)
      Text { textFormat: Text.PlainText; text: figure.label; color: root.dim; font.family: root.fontFamily; font.pixelSize: Style.font.caption }
      Text { textFormat: Text.PlainText; text: figure.value; color: root.foreground; font.family: root.fontFamily; font.pixelSize: Style.font.title; font.weight: Font.DemiBold }
      Text { textFormat: Text.PlainText; text: figure.detail; color: root.dim; font.family: root.fontFamily; font.pixelSize: Style.font.caption; elide: Text.ElideRight; width: parent.width }
    }
  }

  KeyboardPanel {
    id: panel
    anchorItem: button
    owner: root
    bar: root.bar
    open: root.opened
    focusTarget: panel.loadedContent
    contentWidth: panel.fittedContentWidth(Style.space(380))
    contentHeight: panel.fittedContentHeight(panel.loadedContentHeight, Style.space(680))

    content: PanelKeyCatcher {
      implicitHeight: column.implicitHeight
      anchors.fill: parent
      onCloseRequested: root.close()
      onActivateRequested: root.show("rack")
      onTabRequested: function(direction) { root.switchPanel(direction) }
      onTextKey: function(t) { if (t === "r" || t === "R") root.refresh() }

      Flickable {
        anchors.fill: parent
        contentWidth: width
        contentHeight: column.implicitHeight
        clip: true
        boundsBehavior: Flickable.StopAtBounds
        interactive: contentHeight > height
        ScrollBar.vertical: ScrollBar { policy: ScrollBar.AsNeeded }

        Column {
          id: column
          width: parent.width
          spacing: Style.space(12)

          // The model and its state, as Tailscale and Bluetooth head their panels.
          PanelHero {
            id: hero
            width: parent.width
            title: root.running ? root.clip(root.status.model, 32) : "Orbit"
            meta: root.summary
            foreground: root.foreground
            fontFamily: root.fontFamily
            iconOpacity: root.status.reachable === true ? 1.0 : 0.5
            iconComponent: Component {
              OrbitIcon {
                iconSize: Style.font.display
                color: root.status.reachable === true ? root.foreground : root.urgent
                reachable: root.status.reachable === true
                serving: root.status.ready === true
                writing: root.doing !== ""
              }
            }
            trailingControl: Component {
              Row {
                spacing: Style.space(2)
                PanelActionButton {
                  visible: root.running
                  iconText: "󰓛"
                  tooltipText: root.armed === "stop" ? "Click again to stop the model" : "Stop the model"
                  foreground: root.armed === "stop" ? root.urgent : hero.foreground
                  fontFamily: hero.fontFamily
                  onClicked: root.stop()
                }
                PanelActionButton {
                  iconText: "󰏌"
                  tooltipText: "Open Orbit"
                  foreground: hero.foreground
                  fontFamily: hero.fontFamily
                  onClicked: root.show(root.status.ready === true ? "chat" : "rack")
                }
              }
            }
          }

          // Power, memory and speed: three figures side by side.
          Row {
            visible: root.showFigures
            width: parent.width
            spacing: Style.space(4)
            Figure {
              width: (parent.width - 2 * parent.spacing) / 3
              key: "fig:power"
              label: "POWER"
              value: Math.round(Number(root.hasWall ? root.status.wall : root.status.watts) || 0) + " W"
              detail: root.hasWall ? "at the wall" : "graphics cards"
              onActivated: root.show("history")
            }
            Figure {
              width: (parent.width - 2 * parent.spacing) / 3
              key: "fig:memory"
              label: "MEMORY"
              value: Math.round(Number(root.status.memory_used) || 0) + " GB"
              detail: "of " + Math.round(Number(root.status.memory_total) || 0) + " GB"
              onActivated: root.show("rack")
            }
            Figure {
              width: (parent.width - 2 * parent.spacing) / 3
              key: "fig:speed"
              label: "SPEED"
              value: Number(root.status.writing) > 0.5 ? (Number(root.status.writing) >= 100 ? Number(root.status.writing).toFixed(0) : Number(root.status.writing).toFixed(1)) : "–"
              detail: Number(root.status.writing) > 0.5 ? "tokens/s" : (Number(root.status.answering) > 0 ? "answering" : "idle")
              onActivated: root.show(root.status.ready === true ? "chat" : "models")
            }
          }

          ActionRow {
            visible: String(root.status.locked || "") !== ""
            key: "unlock"
            glyph: "󰌾"
            name: "Unlock " + root.clip(root.status.locked, 30)
            detail: "It restarted and waits for its disk password"
            urgent: true
            onActivated: root.unlock()
          }
          ActionRow {
            visible: !root.running && String(root.status.locked || "") === "" && root.status.reachable === true
            key: "start"
            glyph: "󰐊"
            name: root.status.set_up === false ? "Set Orbit up" : "Start a model"
            detail: root.status.set_up === false ? "Orbit finds your devices and does the rest" : "Choose one on the Models page"
            onActivated: root.show(root.status.set_up === false ? "rack" : "models")
          }

          PanelSeparator { foreground: root.foreground; visible: root.devices.length > 0 }

          Column {
            visible: root.devices.length > 0
            width: parent.width
            spacing: Style.space(4)

            PanelSectionHeader {
              text: "DEVICES"
              foreground: root.foreground
              fontFamily: root.fontFamily
            }
            Repeater {
              model: root.devices
              DeviceRow {
                required property var modelData
                device: modelData
              }
            }
          }
        }
      }
    }
  }
}
