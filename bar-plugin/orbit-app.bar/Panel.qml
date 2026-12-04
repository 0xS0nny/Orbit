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

  // The meter at the wall, when there is one (else null).
  readonly property var meter: status.power !== undefined && status.power !== null ? status.power : null

  // Every device: the Sparks first, then the rest of the rack.
  readonly property var devices: {
    var out = []
    var sparks = (status.sparks || []).slice(0, 16)
    for (var i = 0; i < sparks.length; i++) {
      var sp = sparks[i]
      var parts = String(sp.fact || "").split("  ·  ").join(" · ").split(" · ")
      var state = String(sp.state || "")
      out.push({ name: sp.name, address: String(sp.address || ""), kind: "spark", state: state,
        line: state === "" ? "idle" : state,
        info: parts.length >= 3 ? parts[1] + " · " + parts[2] : "", memory: parts.length >= 1 && parts[0] !== "" ? parts[0] : "",
        can_power: sp.can_power === true })
    }
    var others = (status.others || []).slice(0, 8)
    for (var j = 0; j < others.length; j++) {
      var o = others[j]
      out.push({ name: o.name, address: String(o.address || ""), kind: String(o.kind || ""), state: String(o.state || ""),
        line: o.state === "away" ? "away" : String(o.kind || ""), info: "", memory: "", can_power: o.can_power === true })
    }
    return out
  }

  // A device as a tile: its picture (its light on while it is there), its name, what it does;
  // its buttons show at the top while the pointer is on the tile.
  component DeviceTile: CursorSurface {
    id: tile
    property var device: ({})
    readonly property bool away: device.state === "away"
    readonly property bool armedHere: root.armed.indexOf(String(device.address || "") + ":") === 0
    readonly property bool showActions: (tileHover.hovered || armedHere) && !away && String(device.address || "") !== ""

    implicitHeight: tileColumn.implicitHeight + Style.space(14)
    hasCursor: tileHover.hovered
    foreground: root.foreground

    HoverHandler { id: tileHover; cursorShape: Qt.PointingHandCursor }
    TapHandler { onTapped: root.openDevice(tile.device.address) }

    Column {
      id: tileColumn
      anchors.left: parent.left
      anchors.right: parent.right
      anchors.top: parent.top
      anchors.margins: Style.space(7)
      spacing: Style.space(1)

      Item {
        width: parent.width
        height: Style.space(38)
        DeviceIcon {
          anchors.centerIn: parent
          width: Style.space(62)
          height: Style.space(36)
          kind: tile.device.kind === "spark" || tile.device.kind === "storage" || tile.device.kind === "switch" || tile.device.kind === "computer" ? tile.device.kind : "thing"
          color: root.foreground
          urgent: root.urgent
          lit: tile.device.state === "serving" || tile.device.state === "loading" || tile.device.state === "here" || (tile.device.kind === "spark" && tile.device.state === "")
          away: tile.away
          opacity: tile.showActions ? 0.25 : (tile.away ? 0.45 : 1.0)
        }
        Row {
          anchors.centerIn: parent
          visible: tile.showActions
          spacing: Style.space(1)
          PanelActionButton {
            iconText: "󰆍"
            tooltipText: "Terminal"
            foreground: root.foreground
            fontFamily: root.fontFamily
            onClicked: root.shell(tile.device.address)
          }
          PanelActionButton {
            visible: tile.device.can_power === true
            iconText: "󰜉"
            tooltipText: root.armed === tile.device.address + ":restart" ? "Click again to restart" : "Restart"
            foreground: root.armed === tile.device.address + ":restart" ? root.urgent : root.foreground
            fontFamily: root.fontFamily
            onClicked: root.power(tile.device.address, "restart")
          }
          PanelActionButton {
            visible: tile.device.can_power === true
            iconText: "󰐥"
            tooltipText: root.armed === tile.device.address + ":off" ? "Click again to power off" : "Power off"
            foreground: root.armed === tile.device.address + ":off" ? root.urgent : root.foreground
            fontFamily: root.fontFamily
            onClicked: root.power(tile.device.address, "off")
          }
        }
      }
      Text {
        textFormat: Text.PlainText
        width: parent.width
        horizontalAlignment: Text.AlignHCenter
        text: root.clip(tile.device.name, 22)
        color: tile.away ? root.dim : root.foreground
        font.family: root.fontFamily
        font.pixelSize: Style.font.bodySmall
        elide: Text.ElideRight
      }
      Text {
        textFormat: Text.PlainText
        width: parent.width
        horizontalAlignment: Text.AlignHCenter
        text: tile.device.line
        color: tile.away ? root.urgent : (tile.device.state === "serving" ? root.foreground : root.dim)
        font.family: root.fontFamily
        font.pixelSize: Style.font.caption
        elide: Text.ElideRight
      }
      Text {
        textFormat: Text.PlainText
        width: parent.width
        visible: text !== ""
        horizontalAlignment: Text.AlignHCenter
        text: tile.device.info
        color: root.dim
        font.family: root.fontFamily
        font.pixelSize: Style.font.caption
        elide: Text.ElideRight
      }
      Text {
        textFormat: Text.PlainText
        width: parent.width
        visible: text !== ""
        horizontalAlignment: Text.AlignHCenter
        text: tile.device.memory
        color: root.dim
        font.family: root.fontFamily
        font.pixelSize: Style.font.caption
        elide: Text.ElideRight
      }
    }
  }

  // One device or model: a symbol, a name over a quieter line, and its switches.
  component Entry: CursorSurface {
    id: entry
    property string key: ""
    property string glyph: ""
    property string name: ""
    property string detail: ""
    property bool faded: false
    property bool canStop: false
    // A device: its address, and which of terminal / restart / power off it offers.
    property string device: ""
    property bool canShell: false
    property bool canPower: false
    signal stop()
    signal activated()

    width: parent ? parent.width : 0
    implicitHeight: labels.implicitHeight + Style.spacing.rowPaddingX
    hasCursor: root.hovered === key && key !== ""
    foreground: root.foreground

    MouseArea {
      anchors.fill: parent
      hoverEnabled: true
      cursorShape: Qt.PointingHandCursor
      onEntered: root.hovered = entry.key
      onExited: if (root.hovered === entry.key) root.hovered = ""
      onClicked: entry.activated()
    }

    Text {
      id: glyphText
      textFormat: Text.PlainText
      text: entry.glyph
      color: entry.faded ? root.urgent : root.foreground
      opacity: entry.faded ? 0.9 : 1.0
      font.family: root.fontFamily
      font.pixelSize: Style.font.heading
      anchors.left: parent.left
      anchors.leftMargin: Style.space(10)
      anchors.verticalCenter: parent.verticalCenter
    }

    Column {
      id: labels
      anchors.left: glyphText.right
      anchors.leftMargin: Style.space(10)
      anchors.right: actions.left
      anchors.rightMargin: Style.space(8)
      anchors.verticalCenter: parent.verticalCenter
      spacing: Style.space(1)
      Text {
        textFormat: Text.PlainText
        width: parent.width
        text: root.clip(entry.name, 44)
        color: root.foreground
        font.family: root.fontFamily
        font.pixelSize: Style.font.body
        elide: Text.ElideRight
      }
      Text {
        textFormat: Text.PlainText
        width: parent.width
        visible: text !== ""
        text: root.clip(entry.detail, 64)
        color: root.dim
        font.family: root.fontFamily
        font.pixelSize: Style.font.caption
        elide: Text.ElideRight
      }
    }

    Row {
      id: actions
      anchors.right: parent.right
      anchors.rightMargin: Style.space(6)
      anchors.verticalCenter: parent.verticalCenter
      spacing: Style.space(2)

      PanelActionButton {
        visible: entry.canStop
        iconText: "󰓛"
        tooltipText: root.armed === "stop" ? "Click again to stop it" : "Stop this model"
        foreground: root.armed === "stop" ? root.urgent : root.foreground
        fontFamily: root.fontFamily
        onClicked: entry.stop()
      }
      PanelActionButton {
        visible: entry.canShell
        iconText: "󰆍"
        tooltipText: "Open a terminal on it"
        foreground: root.foreground
        fontFamily: root.fontFamily
        onClicked: root.shell(entry.device)
      }
      PanelActionButton {
        visible: entry.canPower
        iconText: "󰜉"
        tooltipText: root.armed === entry.device + ":restart" ? "Click again to restart" : "Restart"
        foreground: root.armed === entry.device + ":restart" ? root.urgent : root.foreground
        fontFamily: root.fontFamily
        onClicked: root.power(entry.device, "restart")
      }
      PanelActionButton {
        visible: entry.canPower
        iconText: "󰐥"
        tooltipText: root.armed === entry.device + ":off" ? "Click again to power off" : "Power off"
        foreground: root.armed === entry.device + ":off" ? root.urgent : root.foreground
        fontFamily: root.fontFamily
        onClicked: root.power(entry.device, "off")
      }
    }
  }


  KeyboardPanel {
    id: panel
    anchorItem: button
    owner: root
    bar: root.bar
    open: root.opened
    focusTarget: panel.loadedContent
    contentWidth: panel.fittedContentWidth(Style.space(400))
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

          PanelHero {
            width: parent.width
            title: "Orbit"
            meta: root.lastAction !== "" ? root.lastAction : root.clip(root.status.headline, 60)
            foreground: root.foreground
            fontFamily: root.fontFamily
            trailingControl: Component {
              Row {
                spacing: Style.space(2)
                PanelActionButton {
                  iconText: "󰑐"
                  tooltipText: "Look again"
                  foreground: root.foreground
                  fontFamily: root.fontFamily
                  onClicked: root.refresh()
                }
                PanelActionButton {
                  iconText: "󰏌"
                  tooltipText: "Open Orbit"
                  foreground: root.foreground
                  fontFamily: root.fontFamily
                  onClicked: root.show("rack")
                }
              }
            }
          }

          PanelSeparator { foreground: root.foreground }

          Column {
            width: parent.width
            spacing: Style.space(6)

            PanelSectionHeader {
              text: "MODEL"
              foreground: root.foreground
              fontFamily: root.fontFamily
            }
            Entry {
              visible: String(root.status.locked || "") !== ""
              key: "unlock"
              glyph: "󰌾"
              name: "Unlock " + root.clip(root.status.locked, 30)
              detail: "It restarted and is waiting for its disk password  ·  click to type it"
              faded: true
              onActivated: root.unlock()
            }
            Entry {
              visible: root.running
              key: "model"
              glyph: "󰚩"
              name: root.status.model
              detail: root.status.loading === true ? "Loading"
                : (Number(root.status.serving) > 0 ? root.status.serving + (Number(root.status.serving) === 1 ? " Spark" : " Sparks") : "Running")
                  + (root.doing !== "" ? "  ·  " + root.doing : "") + "  ·  click to chat"
              canStop: true
              onStop: root.stop()
              onActivated: root.show(root.status.ready === true ? "chat" : "models")
            }
            Entry {
              visible: !root.running && String(root.status.locked || "") === ""
              key: "start"
              glyph: "󰐊"
              name: root.status.set_up === false ? "Set Orbit up" : "Start a model"
              detail: root.status.set_up === false ? "The app finds your devices and does the rest" : "Opens the app's Models page"
              onActivated: root.show(root.status.set_up === false ? "rack" : "models")
            }
          }

          // The rack's power. With a meter at the wall it has its own section: the watts now,
          // the voltage, today and 30 days with what they cost.
          PanelSeparator { foreground: root.foreground; visible: root.meter !== null || Number(root.status.memory_total) > 0 }

          Column {
            visible: root.meter !== null
            width: parent.width
            spacing: Style.space(6)

            PanelSectionHeader {
              text: "POWER AT THE WALL"
              foreground: root.foreground
              fontFamily: root.fontFamily
            }
            CursorSurface {
              id: powerCard
              width: parent.width
              implicitHeight: powerColumn.implicitHeight + Style.spacing.rowPaddingX * 2
              hasCursor: powerHover.hovered
              foreground: root.foreground
              HoverHandler { id: powerHover; cursorShape: Qt.PointingHandCursor }
              TapHandler { onTapped: root.show("history") }

              Column {
                id: powerColumn
                anchors.left: parent.left
                anchors.right: parent.right
                anchors.margins: Style.space(10)
                anchors.verticalCenter: parent.verticalCenter
                spacing: Style.space(8)

                Row {
                  spacing: Style.space(10)
                  Text {
                    textFormat: Text.PlainText
                    text: root.meter && root.meter.watts !== null ? Math.round(Number(root.meter.watts)) + " W" : "–"
                    color: root.foreground
                    font.family: root.fontFamily
                    font.pixelSize: Style.font.display
                    font.weight: Font.DemiBold
                  }
                  Column {
                    anchors.verticalCenter: parent.verticalCenter
                    spacing: Style.space(1)
                    Text {
                      textFormat: Text.PlainText
                      text: root.meter && root.meter.watts !== null ? "the whole rack now" : "the meter does not answer"
                      color: root.foreground
                      font.family: root.fontFamily
                      font.pixelSize: Style.font.bodySmall
                    }
                    Text {
                      textFormat: Text.PlainText
                      text: [root.meter && root.meter.volts ? Number(root.meter.volts).toFixed(0) + " V" : "", root.clip(root.meter ? root.meter.source : "", 34)].filter(function(x) { return x !== "" }).join("  ·  ")
                      color: root.dim
                      font.family: root.fontFamily
                      font.pixelSize: Style.font.caption
                    }
                  }
                }

                Row {
                  width: parent.width
                  Repeater {
                    model: root.meter ? [
                      ["TODAY", root.meter.today_kwh !== null ? Number(root.meter.today_kwh).toFixed(2) + " kWh" : "–", String(root.meter.today_cost || "")],
                      ["30 DAYS", root.meter.month_kwh !== null ? Number(root.meter.month_kwh).toFixed(1) + " kWh" : "–", String(root.meter.month_cost || "")],
                      ["GRAPHICS CARDS", Math.round(Number(root.meter.cards) || 0) + " W", root.meter.watts > 0 && Number(root.meter.cards) > 0 ? Math.round(100 * Number(root.meter.cards) / Number(root.meter.watts)) + " % of it" : ""]
                    ] : []
                    Column {
                      required property var modelData
                      width: powerColumn.width / 3
                      spacing: Style.space(1)
                      Text { textFormat: Text.PlainText; text: modelData[0]; color: root.dim; font.family: root.fontFamily; font.pixelSize: Style.font.caption }
                      Text { textFormat: Text.PlainText; text: modelData[1]; color: root.foreground; font.family: root.fontFamily; font.pixelSize: Style.font.body }
                      Text { textFormat: Text.PlainText; text: modelData[2]; visible: text !== ""; color: root.dim; font.family: root.fontFamily; font.pixelSize: Style.font.caption }
                    }
                  }
                }
              }
            }
          }

          // Without a meter: the graphics cards' watts and the memory, on one line.
          Entry {
            visible: root.meter === null && Number(root.status.memory_total) > 0
            key: "power"
            glyph: "󱐋"
            name: Math.round(Number(root.status.watts) || 0) + " W on the graphics cards"
            detail: Math.round(Number(root.status.memory_used) || 0) + " of " + Math.round(Number(root.status.memory_total) || 0) + " GB memory in use"
            onActivated: root.show("history")
          }

          PanelSeparator { foreground: root.foreground; visible: root.devices.length > 0 }

          // Every device as a tile, side by side: its picture, its name, what it is doing.
          Column {
            visible: root.devices.length > 0
            width: parent.width
            spacing: Style.space(6)

            PanelSectionHeader {
              text: "DEVICES · " + root.devices.length
              foreground: root.foreground
              fontFamily: root.fontFamily
            }
            Grid {
              id: tiles
              width: parent.width
              columns: 3
              rowSpacing: Style.space(4)
              columnSpacing: Style.space(4)
              Repeater {
                model: root.devices
                DeviceTile {
                  required property var modelData
                  width: (tiles.width - 2 * tiles.columnSpacing) / 3
                  device: modelData
                }
              }
            }
          }
        }
      }
    }
  }
}
