import QtQuick

// Authentic Siri / Apple Intelligence glowing 3D iridescent plasma sphere.
// Reacts smoothly at 60 FPS to live microphone audioLevel (expanding, swirling faster,
// and flaring its cyan/blue/violet/magenta/coral ribbons on every spoken syllable).
Item {
  id: orb

  property real audioLevel: 0.0
  property string mode: "listening" // listening | thinking | tool | speaking
  property bool isLocal: false
  property bool animated: true

  property real phase: 0.0
  property real smoothedAudio: 0.0

  // Smoothly chase target audioLevel and advance organic plasma phase at 60 FPS
  Timer {
    interval: 16
    repeat: true
    running: orb.visible && orb.animated
    onTriggered: {
      var target = Math.max(0, Math.min(1, orb.audioLevel))
      // Fast attack on voice spikes, silky decay on silence
      var rate = target > orb.smoothedAudio ? 0.34 : 0.14
      orb.smoothedAudio = orb.smoothedAudio + (target - orb.smoothedAudio) * rate
      var speed = orb.mode === "listening"
        ? (0.045 + orb.smoothedAudio * 0.18)
        : (orb.mode === "speaking" ? 0.085 : 0.065)
      orb.phase = (orb.phase + speed) % (Math.PI * 200)
      orbCanvas.requestPaint()
    }
  }

  onVisibleChanged: if (visible) orbCanvas.requestPaint()

  Canvas {
    id: orbCanvas
    anchors.fill: parent
    antialiasing: true
    renderTarget: Canvas.FramebufferObject
    renderStrategy: Canvas.Cooperative

    onPaint: {
      var ctx = getContext("2d")
      var w = width
      var h = height
      if (w <= 2 || h <= 2) return

      ctx.reset()
      ctx.clearRect(0, 0, w, h)

      var cx = w * 0.5
      var cy = h * 0.5
      var a = orb.smoothedAudio
      var t = orb.phase
      var maxR = Math.min(w, h) * 0.495
      var baseR = Math.min(w, h) * (0.31 + a * 0.042)

      // 1. Voice-reactive outer RGB bloom halo — strictly contained inside maxR
      // so it always fades to 0 alpha well before the square canvas bounds!
      var haloR = Math.min(maxR, baseR * (1.36 + a * 0.20))
      var haloGrad = ctx.createRadialGradient(cx, cy, baseR * 0.55, cx, cy, haloR)
      if (orb.isLocal) {
        haloGrad.addColorStop(0.0, "rgba(16, 220, 165, " + (0.34 + a * 0.30).toFixed(3) + ")")
        haloGrad.addColorStop(0.55, "rgba(6, 200, 255, " + (0.14 + a * 0.16).toFixed(3) + ")")
        haloGrad.addColorStop(0.92, "rgba(6, 200, 255, 0.0)")
        haloGrad.addColorStop(1.0, "rgba(6, 200, 255, 0.0)")
      } else {
        haloGrad.addColorStop(0.0, "rgba(148, 72, 255, " + (0.36 + a * 0.32).toFixed(3) + ")")
        haloGrad.addColorStop(0.52, "rgba(56, 210, 255, " + (0.15 + a * 0.18).toFixed(3) + ")")
        haloGrad.addColorStop(0.92, "rgba(244, 63, 142, 0.0)")
        haloGrad.addColorStop(1.0, "rgba(244, 63, 142, 0.0)")
      }
      ctx.fillStyle = haloGrad
      ctx.beginPath()
      ctx.arc(cx, cy, haloR, 0, Math.PI * 2)
      ctx.fill()

      // 2. Clip inside the glass sphere
      ctx.save()
      ctx.beginPath()
      ctx.arc(cx, cy, baseR, 0, Math.PI * 2)
      ctx.clip()

      // Deep dark iridescent core background
      var bgGrad = ctx.createRadialGradient(
        cx - baseR * 0.25, cy - baseR * 0.25, baseR * 0.1,
        cx, cy, baseR
      )
      if (orb.isLocal) {
        bgGrad.addColorStop(0.0, "#103242")
        bgGrad.addColorStop(1.0, "#050d16")
      } else {
        bgGrad.addColorStop(0.0, "#241242")
        bgGrad.addColorStop(1.0, "#070714")
      }
      ctx.fillStyle = bgGrad
      ctx.fillRect(0, 0, w, h)

      // 3. Swirling additive Siri plasma ribbons/lobes (react to voice!)
      ctx.globalCompositeOperation = "lighter"
      var lobes = orb.isLocal ? [
        { ang: t * 1.00,             rx: 0.78, ry: 0.42, c1: "rgba(16, 235, 165, 0.92)", c2: "rgba(16, 235, 165, 0.0)" },
        { ang: -t * 1.25 + 1.4,      rx: 0.72, ry: 0.38, c1: "rgba(6, 224, 255, 0.90)",  c2: "rgba(6, 224, 255, 0.0)" },
        { ang: t * 0.85 + 2.8,       rx: 0.68, ry: 0.46, c1: "rgba(75, 158, 255, 0.85)", c2: "rgba(75, 158, 255, 0.0)" },
        { ang: -t * 1.50 + 4.1,      rx: 0.55, ry: 0.32, c1: "rgba(180, 255, 230, 0.72)",c2: "rgba(180, 255, 230, 0.0)" }
      ] : [
        { ang: t * 1.05,             rx: 0.84, ry: 0.44, c1: "rgba(6, 224, 255, 0.95)",  c2: "rgba(6, 224, 255, 0.0)" },
        { ang: -t * 1.30 + 1.25,     rx: 0.78, ry: 0.42, c1: "rgba(248, 52, 148, 0.92)", c2: "rgba(248, 52, 148, 0.0)" },
        { ang: t * 0.90 + 2.55,      rx: 0.80, ry: 0.48, c1: "rgba(138, 62, 255, 0.90)", c2: "rgba(138, 62, 255, 0.0)" },
        { ang: -t * 1.15 + 3.90,     rx: 0.70, ry: 0.36, c1: "rgba(59, 130, 246, 0.88)", c2: "rgba(59, 130, 246, 0.0)" },
        { ang: t * 1.45 + 5.10,      rx: 0.62, ry: 0.32, c1: "rgba(255, 148, 66, 0.78)", c2: "rgba(255, 148, 66, 0.0)" }
      ]

      for (var i = 0; i < lobes.length; i++) {
        var lb = lobes[i]
        var orbit = baseR * (0.20 + a * 0.22)
        var lx = cx + Math.cos(lb.ang) * orbit
        var ly = cy + Math.sin(lb.ang * 1.15) * orbit

        ctx.save()
        ctx.translate(lx, ly)
        ctx.rotate(lb.ang * 0.7)
        var sx = lb.rx * (1.0 + a * 0.28)
        var sy = lb.ry * (1.0 + a * 0.38)
        ctx.scale(sx, sy)

        var rg = ctx.createRadialGradient(0, 0, baseR * 0.05, 0, 0, baseR * 0.95)
        rg.addColorStop(0.0, lb.c1)
        rg.addColorStop(1.0, lb.c2)
        ctx.fillStyle = rg
        ctx.beginPath()
        ctx.arc(0, 0, baseR * 0.95, 0, Math.PI * 2)
        ctx.fill()
        ctx.restore()
      }

      // 4. Inner voice-reactive luminous core flash
      var coreGrad = ctx.createRadialGradient(cx, cy, 0, cx, cy, baseR * (0.48 + a * 0.34))
      coreGrad.addColorStop(0.0, "rgba(255, 255, 255, " + (0.42 + a * 0.48).toFixed(3) + ")")
      coreGrad.addColorStop(0.5, "rgba(210, 235, 255, " + (0.14 + a * 0.24).toFixed(3) + ")")
      coreGrad.addColorStop(1.0, "rgba(255, 255, 255, 0.0)")
      ctx.fillStyle = coreGrad
      ctx.beginPath()
      ctx.arc(cx, cy, baseR * (0.48 + a * 0.34), 0, Math.PI * 2)
      ctx.fill()

      ctx.globalCompositeOperation = "source-over"

      // 5. Crisp 3D glass specular highlight (top-left crescent)
      var specGrad = ctx.createRadialGradient(
        cx - baseR * 0.34, cy - baseR * 0.38, baseR * 0.04,
        cx - baseR * 0.22, cy - baseR * 0.26, baseR * 0.65
      )
      specGrad.addColorStop(0.0, "rgba(255, 255, 255, 0.58)")
      specGrad.addColorStop(0.45, "rgba(255, 255, 255, 0.14)")
      specGrad.addColorStop(1.0, "rgba(255, 255, 255, 0.0)")
      ctx.fillStyle = specGrad
      ctx.beginPath()
      ctx.arc(cx, cy, baseR, 0, Math.PI * 2)
      ctx.fill()

      ctx.restore()

      // 6. Delicate luminous sphere rim
      ctx.strokeStyle = orb.isLocal
        ? "rgba(120, 255, 215, " + (0.45 + a * 0.35).toFixed(3) + ")"
        : "rgba(215, 225, 255, " + (0.38 + a * 0.42).toFixed(3) + ")"
      ctx.lineWidth = 1.1
      ctx.beginPath()
      ctx.arc(cx, cy, baseR - 0.5, 0, Math.PI * 2)
      ctx.stroke()
    }
  }
}
