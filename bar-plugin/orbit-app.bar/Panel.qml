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
  // A coding agent on the model (Omarchy's default agent, when Orbit can start it), in a
  // terminal in your home folder; with a kind, asked to make one in Omarchy's own words.
  readonly property string agentName: String(status.agent || "OpenCode")
  property bool makesOpen: false
  readonly property var makes: [
    { glyph: "󰏘", label: "a theme", kind: "theme" },
    { glyph: "󰐱", label: "a plugin", kind: "plugin" },
    { glyph: "󰣆", label: "an app", kind: "app" },
    { glyph: "󰊴", label: "a game", kind: "game" }
  ]
  function agent(kind) {
    if (["", "theme", "plugin", "app", "game"].indexOf(String(kind)) < 0) return
    root.makesOpen = false
    Quickshell.execDetached(orbit(kind === "" ? ["--agent"] : ["--agent", String(kind)]))
    root.close()
  }
  // The make icons fold back when another line is pointed at.
  onHoveredChanged: if (root.hovered !== "" && root.hovered !== "model") root.makesOpen = false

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

  // One device or model: a symbol, a name over a quieter line, and its switches.
  component Entry: CursorSurface {
    id: entry
    property string key: ""
    property string glyph: ""
    property string name: ""
    property string detail: ""
    property bool faded: false
    property bool canStop: false
    // The model that answers: a coding agent on it (>_), and the make icons (sparkles).
    property bool canAgent: false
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

      // Making something with the agent on this model, as the Agents panel's make icons do:
      // the sparkles open into a theme, a plugin, an app and a game.
      PanelActionButton {
        visible: entry.canAgent && !root.makesOpen
        iconText: "󰙴"
        tooltipText: "Make something with " + root.agentName + " on this model"
        foreground: root.foreground
        fontFamily: root.fontFamily
        onClicked: root.makesOpen = true
      }
      Repeater {
        model: entry.canAgent && root.makesOpen ? root.makes : []
        PanelActionButton {
          required property var modelData
          iconText: modelData.glyph
          tooltipText: "Make " + modelData.label + " with " + root.agentName + " on this model"
          foreground: root.foreground
          fontFamily: root.fontFamily
          onClicked: root.agent(modelData.kind)
        }
      }
      PanelActionButton {
        visible: entry.canAgent
        iconText: "󰞷"
        tooltipText: "Open " + root.agentName + " on this model"
        foreground: root.foreground
        fontFamily: root.fontFamily
        onClicked: root.agent("")
      }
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
              detail: root.status.trouble === true ? "Needs attention  ·  click to see"
                : root.status.loading === true ? "Loading"
                : (Number(root.status.serving) > 0 ? root.status.serving + (Number(root.status.serving) === 1 ? " Spark" : " Sparks") : "Running")
                  + (root.doing !== "" ? "  ·  " + root.doing : "") + "  ·  click to chat"
              canStop: true
              canAgent: root.status.ready === true
              onStop: root.stop()
              onActivated: root.show(root.status.ready === true ? "chat" : root.status.trouble === true ? "rack" : "models")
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

          PanelSeparator { foreground: root.foreground; visible: (root.status.sparks || []).length > 0 }

          Column {
            visible: (root.status.sparks || []).length > 0
            width: parent.width
            spacing: Style.space(6)

            PanelSectionHeader {
              text: "SPARKS · " + (root.status.sparks || []).length
              foreground: root.foreground
              fontFamily: root.fontFamily
            }
            Repeater {
              model: (root.status.sparks || []).slice(0, 16)
              Entry {
                required property var modelData
                key: "dev:" + modelData.name
                glyph: "󰍛"
                name: modelData.name
                detail: [String(modelData.state || ""), String(modelData.fact || "")].filter(function(x) { return x !== "" }).join(" · ")
                faded: modelData.state === "away"
                device: String(modelData.address || "")
                canShell: device !== "" && modelData.state !== "away"
                canPower: modelData.can_power === true && modelData.state !== "away"
                onActivated: root.openDevice(device)
              }
            }
          }

          PanelSeparator { foreground: root.foreground; visible: (root.status.others || []).length > 0 }

          Column {
            visible: (root.status.others || []).length > 0
            width: parent.width
            spacing: Style.space(6)

            PanelSectionHeader {
              text: "RACK"
              foreground: root.foreground
              fontFamily: root.fontFamily
            }
            Repeater {
              model: (root.status.others || []).slice(0, 8)
              Entry {
                required property var modelData
                key: "dev:" + modelData.name
                glyph: modelData.kind === "storage" ? "󰋊" : (modelData.kind === "switch" ? "󰈀" : "󰒋")
                name: modelData.name
                detail: [String(modelData.kind || ""), modelData.state === "away" ? "away" : ""].filter(function(x) { return x !== "" }).join(" · ")
                faded: modelData.state === "away"
                device: String(modelData.address || "")
                canShell: device !== "" && modelData.state !== "away"
                canPower: modelData.can_power === true && modelData.state !== "away"
                onActivated: root.openDevice(device)
              }
            }
            Entry {
              visible: Number(root.status.memory_total) > 0
              key: "power"
              glyph: "󱐋"
              name: Math.round(Number(root.status.watts) || 0) + " W on the graphics cards"
              detail: Math.round(Number(root.status.memory_used) || 0) + " of " + Math.round(Number(root.status.memory_total) || 0) + " GB memory in use"
              onActivated: root.show("history")
            }
          }
        }
      }
    }
  }
}
