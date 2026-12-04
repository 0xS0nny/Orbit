import QtQuick

// A device as the app draws it on its rack page (src/devices.rs): a DGX Spark, a low desktop
// computer, a four-bay storage box, a rack switch, or a small box for anything else. Drawn in
// the bar's own colour; its light is on while the device is there (and bright while it serves).
Canvas {
  id: icon
  property string kind: "thing"
  property color color: "#cacccc"
  property color urgent: "#a55555"
  property bool lit: false
  property bool away: false

  implicitWidth: 64
  implicitHeight: 36
  opacity: away ? 0.45 : 1.0
  antialiasing: true

  onKindChanged: requestPaint()
  onColorChanged: requestPaint()
  onLitChanged: requestPaint()
  onAwayChanged: requestPaint()
  onWidthChanged: requestPaint()
  onHeightChanged: requestPaint()

  function rgba(a) { return Qt.rgba(icon.color.r, icon.color.g, icon.color.b, a) }
  function noise(i) {
    var x = Math.imul(i, 0x9E3779B9) ^ 0x85EBCA6B
    x ^= x >>> 15
    x = Math.imul(x, 0x2C1B3C6D)
    x ^= x >>> 12
    return ((x >>> 0) % 1000) / 1000
  }
  function rect(ctx, x, y, w, h, r) {
    r = Math.max(0, Math.min(r, w / 2, h / 2))
    ctx.beginPath()
    ctx.roundedRect(x, y, w, h, r, r)
  }

  onPaint: {
    var ctx = getContext("2d")
    ctx.reset()
    var w = width, h = height
    var look = {
      body: rgba(0.10), side: rgba(0.22), edge: rgba(0.55), detail: rgba(1.0),
      state: icon.away ? icon.urgent : (icon.lit ? rgba(1.0) : rgba(0.22))
    }
    ctx.lineWidth = 1
    if (kind === "spark") spark(ctx, w / 2 - 2, h / 2 + 3, (w - 16) / 65, look)
    else if (kind === "storage") storage(ctx, w / 2, h / 2, (h - 2) / 40, look)
    else if (kind === "switch") rackSwitch(ctx, 8, h / 2 - 7, w - 16, 14, look)
    else if (kind === "computer") computer(ctx, w / 2, h / 2, (h - 6) / 25 * 0.82, look)
    else thing(ctx, w / 2, h / 2, (h - 6) / 25 * 0.82, look)
  }

  function spark(ctx, cx, cy, k, look) {
    var w = 58 * k, h = 21 * k, d = 7 * k
    var x0 = cx - w / 2, y0 = cy - h / 2
    ctx.beginPath()
    ctx.moveTo(x0 + 2 * k, y0); ctx.lineTo(x0 + d + 2 * k, y0 - d); ctx.lineTo(x0 + w + d - 2 * k, y0 - d); ctx.lineTo(x0 + w - 2 * k, y0); ctx.closePath()
    ctx.fillStyle = look.side; ctx.fill(); ctx.strokeStyle = look.edge; ctx.stroke()
    ctx.beginPath()
    ctx.moveTo(x0 + w - 1, y0 + 1); ctx.lineTo(x0 + w + d - 2 * k, y0 - d); ctx.lineTo(x0 + w + d - 2 * k, y0 + h - d - 2 * k); ctx.lineTo(x0 + w - 1, y0 + h - 1); ctx.closePath()
    ctx.fillStyle = look.side; ctx.fill()
    rect(ctx, x0, y0, w, h, 2.5 * k)
    ctx.fillStyle = look.body; ctx.fill(); ctx.strokeStyle = look.edge; ctx.stroke()
    // The foam front: a dense, irregular speckle between the two slots.
    var fx0 = x0 + 9 * k, fx1 = x0 + w - 9 * k
    var cols = Math.floor((fx1 - fx0) / (2.6 * k)), rows = Math.floor((h - 5 * k) / (2.6 * k))
    ctx.fillStyle = rgba(0.42)
    for (var r = 0; r < rows; r++) {
      for (var c = 0; c < cols; c++) {
        var i = r * 97 + c
        ctx.beginPath()
        ctx.arc(fx0 + c * 2.6 * k + noise(i) * 1.3 * k, y0 + 3 * k + r * 2.6 * k + noise(i + 7777) * 1.3 * k, (0.45 + noise(i + 333) * 0.45) * k, 0, 2 * Math.PI)
        ctx.fill()
      }
    }
    var slots = [[x0 + 3.5 * k, true], [x0 + w - 6.5 * k, false]]
    for (var s = 0; s < slots.length; s++) {
      rect(ctx, slots[s][0], cy - 6.5 * k, 3 * k, 13 * k, 1.5 * k)
      ctx.fillStyle = rgba(0.35); ctx.fill()
      if (slots[s][1]) {
        rect(ctx, slots[s][0] + 0.8 * k, cy - 4.5 * k, 1.4 * k, 9 * k, 0.7 * k)
        ctx.fillStyle = look.state; ctx.fill()
      }
    }
  }

  function computer(ctx, cx, cy, k, look) {
    var w = 52 * k, h = 25 * k
    var x0 = cx - w / 2, y0 = cy - h / 2
    rect(ctx, x0, y0, w, h, 6 * k)
    ctx.fillStyle = look.body; ctx.fill(); ctx.strokeStyle = look.edge; ctx.stroke()
    rect(ctx, x0 + 3 * k, y0 + h - 2.5 * k, w - 6 * k, 3.5 * k, 1.5 * k)
    ctx.fillStyle = rgba(0.40); ctx.fill()
    ctx.fillStyle = rgba(0.35)
    var n = Math.floor((w - 10 * k) / (1.8 * k))
    for (var i = 0; i < n; i++) { ctx.beginPath(); ctx.arc(x0 + 5 * k + i * 1.8 * k, y0 + h - 0.9 * k, 0.4 * k, 0, 2 * Math.PI); ctx.fill() }
    var py = y0 + h - 9 * k
    ctx.fillStyle = rgba(0.75)
    rect(ctx, x0 + 7 * k, py, 1.3 * k, 4.2 * k, 0.6 * k); ctx.fill()
    rect(ctx, x0 + 10.5 * k, py, 1.3 * k, 4.2 * k, 0.6 * k); ctx.fill()
    rect(ctx, x0 + 14.5 * k, py + 1.4 * k, 8 * k, 1.3 * k, 0.6 * k); ctx.fill()
    ctx.beginPath(); ctx.arc(x0 + w - 7 * k, py + 2 * k, 1.0 * k, 0, 2 * Math.PI); ctx.fillStyle = look.state; ctx.fill()
  }

  function storage(ctx, cx, cy, k, look) {
    var w = 42 * k, h = 40 * k
    var x0 = cx - w / 2, y0 = cy - h / 2
    rect(ctx, x0, y0, w, h, 3.5 * k)
    ctx.fillStyle = rgba(0.16); ctx.fill(); ctx.strokeStyle = look.edge; ctx.stroke()
    var bw = (w - 7 * k) / 4
    for (var i = 0; i < 4; i++) {
      var x = x0 + 2.5 * k + i * (bw + 0.67 * k)
      rect(ctx, x, y0 + 2.5 * k, bw, 25 * k, 1.5 * k); ctx.fillStyle = rgba(0.30); ctx.fill()
      rect(ctx, x + 1.6 * k, y0 + 4.5 * k, bw - 3.2 * k, 3 * k, 1 * k); ctx.fillStyle = rgba(0.30); ctx.fill()
    }
    var sy = y0 + 30.5 * k
    rect(ctx, x0 + 3 * k, sy + 1 * k, 5 * k, 3 * k, 1 * k); ctx.fillStyle = rgba(0.45); ctx.fill()
    for (var j = 0; j < 5; j++) {
      ctx.beginPath(); ctx.arc(x0 + 12 * k + j * 3 * k, sy + 2.5 * k, 0.8 * k, 0, 2 * Math.PI)
      ctx.fillStyle = j === 0 ? look.state : rgba(0.25); ctx.fill()
    }
    rect(ctx, x0 + 29 * k, sy + 1.8 * k, 7 * k, 1.2 * k, 0.6 * k); ctx.fillStyle = rgba(0.6); ctx.fill()
  }

  function rackSwitch(ctx, rx, ry, rw, rh, look) {
    var ears = [rx - rh * 0.45, rx + rw]
    for (var e = 0; e < 2; e++) {
      rect(ctx, ears[e], ry + rh * 0.05, rh * 0.45, rh * 0.9, 2)
      ctx.fillStyle = look.body; ctx.fill(); ctx.strokeStyle = look.edge; ctx.stroke()
    }
    rect(ctx, rx, ry, rw, rh, 3)
    ctx.fillStyle = look.body; ctx.fill(); ctx.strokeStyle = look.edge; ctx.stroke()
    var pw = rw * 0.036, ph = rh * 0.42, py = ry + rh * 0.45
    for (var i = 0; i < 12; i++) {
      var x = rx + rw * (0.06 + i * 0.047)
      rect(ctx, x - pw / 2, py, pw, ph, 1); ctx.fillStyle = rgba(0.30); ctx.fill()
      rect(ctx, x - pw * 0.3, py - rh * 0.13, pw * 0.6, rh * 0.07, 0.5); ctx.fillStyle = i % 3 === 0 ? look.state : rgba(0.14); ctx.fill()
    }
    ctx.strokeStyle = rgba(0.35)
    var cages = [[0, 0], [1, 0], [0, 1], [1, 1]]
    for (var c = 0; c < 4; c++) {
      rect(ctx, rx + rw * (0.655 + cages[c][0] * 0.042), ry + rh * (0.16 + cages[c][1] * 0.38), rw * 0.036, rh * 0.30, 1); ctx.stroke()
    }
    for (var l = 0; l < 4; l++) {
      ctx.beginPath(); ctx.arc(rx + rw * 0.83, ry + rh * (0.2 + l * 0.19), 1.1, 0, 2 * Math.PI)
      ctx.fillStyle = l < 2 ? look.state : rgba(0.15); ctx.fill()
    }
  }

  function thing(ctx, cx, cy, k, look) {
    var w = 22 * k, h = 16 * k
    rect(ctx, cx - w / 2, cy - h / 2, w, h, 3 * k)
    ctx.fillStyle = look.body; ctx.fill(); ctx.strokeStyle = look.edge; ctx.stroke()
    ctx.beginPath(); ctx.arc(cx + w / 2 - 4 * k, cy + h / 2 - 4 * k, 0.8 * k, 0, 2 * Math.PI)
    ctx.fillStyle = look.state; ctx.fill()
  }
}
