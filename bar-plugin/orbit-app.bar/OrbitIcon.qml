import QtQuick

// The Orbit symbol, the same one the app window and its icon show: a hub,
// its tilted orbit and one body, cut out of the orbit so it reads on any bar.
// Drawn in one colour like the other bar icons; faded when the hub is away.
Canvas {
  id: icon

  property real iconSize: 16
  property color color: "white"
  // Kept for the panel's sake; the symbol itself no longer changes with them.
  property var lights: ["idle"]
  property bool reachable: true
  // A model is serving: the body travels its orbit, slowly; faster while the model writes.
  property bool serving: false
  property bool writing: false
  property real phase: 0

  Timer {
    interval: 50
    running: icon.serving && icon.visible
    repeat: true
    // One turn in 8 seconds while it waits, in 2 while it writes.
    onTriggered: icon.phase = (icon.phase + (icon.writing ? 9.0 : 2.25)) % 360
  }
  onPhaseChanged: requestPaint()
  onServingChanged: { if (!serving) phase = 0; requestPaint() }

  // The canvas hugs the symbol's own outline: the bar scales every icon by its
  // box, so a square box with empty corners would make this one look smaller.
  readonly property real markX: 1.331
  readonly property real markY: 3.903
  readonly property real markW: 21.338
  readonly property real markH: 15.434
  width: iconSize
  height: iconSize * markH / markW
  opacity: reachable ? 1.0 : 0.5
  antialiasing: true

  onColorChanged: requestPaint()
  onIconSizeChanged: requestPaint()

  onPaint: {
    var ctx = getContext("2d")
    ctx.reset()
    // The symbol is drawn in a 24-unit box, like the app's own, cropped to its outline.
    var s = width / markW
    ctx.scale(s, s)
    ctx.translate(-markX, -markY)
    var tilt = -25 * Math.PI / 180
    var rx = 10, ry = 4.6
    ctx.strokeStyle = icon.color
    ctx.fillStyle = icon.color

    // The orbit, bolder than in the window: at 12 pixels a thin line looks lighter than the solid icons beside it.
    ctx.lineWidth = 2.8
    ctx.save()
    ctx.translate(12, 12)
    ctx.rotate(tilt)
    ctx.beginPath()
    ctx.ellipse(-rx, -ry, rx * 2, ry * 2)
    ctx.stroke()
    ctx.restore()

    // Where the body sits on the orbit.
    var a = (-20 - icon.phase) * Math.PI / 180
    var x = rx * Math.cos(a), y = ry * Math.sin(a)
    var bx = 12 + x * Math.cos(tilt) - y * Math.sin(tilt)
    var by = 12 + x * Math.sin(tilt) + y * Math.cos(tilt)

    // Cut a gap out of the orbit around the body.
    ctx.globalCompositeOperation = "destination-out"
    ctx.beginPath()
    ctx.arc(bx, by, 4.1, 0, Math.PI * 2)
    ctx.fill()
    ctx.globalCompositeOperation = "source-over"

    ctx.beginPath()
    ctx.arc(12, 12, 3.4, 0, Math.PI * 2)
    ctx.fill()
    ctx.beginPath()
    ctx.arc(bx, by, 2.7, 0, Math.PI * 2)
    ctx.fill()
  }
}
