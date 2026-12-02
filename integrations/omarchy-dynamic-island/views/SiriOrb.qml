import QtQuick

// Authentic Siri / Apple Intelligence glowing 3D iridescent plasma sphere.
// - "listening" / "speaking": voice-reactive swirling iridescent plasma ribbons
// - "thinking" / "tool": unmistakable luminous counter-rotating loading arcs & pulsing core
// Outer halo is strictly contained inside maxR so square canvas edges NEVER appear.
Item {
  id: orb

  property real audioLevel: 0.0
  property string mode: "listening" // listening | thinking | tool | speaking
  property bool isLocal: false
  property bool animated: true

  property real phase: 0.0
  property real smoothedAudio: 0.0

  // 60 FPS animation loop while visible
  Timer {
    interval: 16
    repeat: true
    running: orb.visible && orb.animated
    onTriggered: {
      var target = Math.max(0, Math.min(1, orb.audioLevel))
      var rate = target > orb.smoothedAudio ? 0.34 : 0.14
      orb.smoothedAudio = orb.smoothedAudio + (target - orb.smoothedAudio) * rate
      var isLoading = orb.mode === "thinking" || orb.mode === "tool"
      var speed = isLoading
        ? 0.095
        : (orb.mode === "listening"
          ? (0.045 + orb.smoothedAudio * 0.18)
          : 0.08)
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
      var isLoading = orb.mode === "thinking" || orb.mode === "tool"
      var maxR = Math.min(w, h) * 0.495
      var pulse = isLoading ? (Math.sin(t * 1.4) * 0.014) : (a * 0.036)
      var baseR = Math.min(w, h) * (0.35 + pulse)

      // 1. Voice/state-reactive outer halo — strictly contained inside maxR (zero square clipping!)
      var haloR = Math.min(maxR, baseR * (1.33 + (isLoading ? 0.06 : a * 0.16)))
      var haloGrad = ctx.createRadialGradient(cx, cy, baseR * 0.60, cx, cy, haloR)
      if (orb.isLocal) {
        haloGrad.addColorStop(0.0, "rgba(16, 220, 165, " + (0.34 + a * 0.28).toFixed(3) + ")")
        haloGrad.addColorStop(0.55, "rgba(6, 200, 255, " + (0.14 + a * 0.14).toFixed(3) + ")")
        haloGrad.addColorStop(0.92, "rgba(6, 200, 255, 0.0)")
        haloGrad.addColorStop(1.0, "rgba(6, 200, 255, 0.0)")
      } else if (isLoading) {
        var lh = 0.28 + Math.sin(t * 1.4) * 0.10
        haloGrad.addColorStop(0.0, "rgba(96, 165, 250, " + lh.toFixed(3) + ")")
        haloGrad.addColorStop(0.55, "rgba(168, 85, 247, " + (lh * 0.45).toFixed(3) + ")")
        haloGrad.addColorStop(0.92, "rgba(168, 85, 247, 0.0)")
        haloGrad.addColorStop(1.0, "rgba(168, 85, 247, 0.0)")
      } else {
        haloGrad.addColorStop(0.0, "rgba(148, 72, 255, " + (0.36 + a * 0.30).toFixed(3) + ")")
        haloGrad.addColorStop(0.52, "rgba(56, 210, 255, " + (0.15 + a * 0.16).toFixed(3) + ")")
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

      // Deep iridescent core background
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

      ctx.globalCompositeOperation = "lighter"

      if (isLoading) {
        // ============================================================
        // THINKING / LOADING MODE: Counter-rotating luminous comet arcs
        // + rhythmic concentric energy pulse so loading is unmistakable!
        // ============================================================
        var breathe = 0.5 + 0.5 * Math.sin(t * 1.8)

        // Soft pulsing deep nebula core
        var nebGrad = ctx.createRadialGradient(cx, cy, 0, cx, cy, baseR * (0.55 + breathe * 0.18))
        nebGrad.addColorStop(0.0, "rgba(120, 185, 255, " + (0.38 + breathe * 0.24).toFixed(3) + ")")
        nebGrad.addColorStop(0.55, "rgba(147, 51, 234, " + (0.24 + breathe * 0.16).toFixed(3) + ")")
        nebGrad.addColorStop(1.0, "rgba(147, 51, 234, 0.0)")
        ctx.fillStyle = nebGrad
        ctx.beginPath()
        ctx.arc(cx, cy, baseR * 0.85, 0, Math.PI * 2)
        ctx.fill()

        // Outer clockwise comet arc (Cyan -> Violet)
        var rOuter = baseR * 0.68
        var a1 = t * 1.35
        var arcLen1 = Math.PI * 1.15
        for (var s = 0; s < 16; s++) {
          var frac = s / 15.0
          var segStart = a1 - arcLen1 * (1.0 - frac)
          var segEnd = segStart + arcLen1 / 14.0
          ctx.strokeStyle = "rgba(56, 217, 255, " + (frac * frac * 0.92).toFixed(3) + ")"
          ctx.lineWidth = baseR * (0.05 + frac * 0.085)
          ctx.lineCap = "round"
          ctx.beginPath()
          ctx.arc(cx, cy, rOuter, segStart, segEnd)
          ctx.stroke()
        }
        // Bright comet head on outer arc
        var hx1 = cx + Math.cos(a1) * rOuter
        var hy1 = cy + Math.sin(a1) * rOuter
        var head1 = ctx.createRadialGradient(hx1, hy1, 0, hx1, hy1, baseR * 0.22)
        head1.addColorStop(0.0, "rgba(255, 255, 255, 0.98)")
        head1.addColorStop(0.45, "rgba(56, 217, 255, 0.72)")
        head1.addColorStop(1.0, "rgba(56, 217, 255, 0.0)")
        ctx.fillStyle = head1
        ctx.beginPath()
        ctx.arc(hx1, hy1, baseR * 0.22, 0, Math.PI * 2)
        ctx.fill()

        // Inner counter-clockwise comet arc (Rose Magenta -> Violet)
        var rInner = baseR * 0.42
        var a2 = -t * 1.85 + Math.PI * 0.6
        var arcLen2 = Math.PI * 1.05
        for (var k = 0; k < 14; k++) {
          var f2 = k / 13.0
          var seg2Start = a2 + arcLen2 * (1.0 - f2)
          var seg2End = seg2Start - arcLen2 / 12.0
          ctx.strokeStyle = "rgba(244, 63, 142, " + (f2 * f2 * 0.88).toFixed(3) + ")"
          ctx.lineWidth = baseR * (0.04 + f2 * 0.07)
          ctx.lineCap = "round"
          ctx.beginPath()
          ctx.arc(cx, cy, rInner, seg2End, seg2Start)
          ctx.stroke()
        }
        var hx2 = cx + Math.cos(a2) * rInner
        var hy2 = cy + Math.sin(a2) * rInner
        var head2 = ctx.createRadialGradient(hx2, hy2, 0, hx2, hy2, baseR * 0.18)
        head2.addColorStop(0.0, "rgba(255, 255, 255, 0.95)")
        head2.addColorStop(0.45, "rgba(244, 63, 142, 0.68)")
        head2.addColorStop(1.0, "rgba(244, 63, 142, 0.0)")
        ctx.fillStyle = head2
        ctx.beginPath()
        ctx.arc(hx2, hy2, baseR * 0.18, 0, Math.PI * 2)
        ctx.fill()

        // Expanding rhythmic sonar pulse ring inside sphere
        var wavePhase = (t * 0.55) % 1.0
        var waveR = baseR * (0.14 + wavePhase * 0.78)
        ctx.strokeStyle = "rgba(210, 225, 255, " + ((1.0 - wavePhase) * 0.38).toFixed(3) + ")"
        ctx.lineWidth = 1.4
        ctx.beginPath()
        ctx.arc(cx, cy, waveR, 0, Math.PI * 2)
        ctx.stroke()
      } else {
        // ============================================================
        // LISTENING / SPEAKING MODE: Voice-reactive swirling plasma lobes
        // ============================================================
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
          var sx = lb.rx * (1.0 + a * 0.26)
          var sy = lb.ry * (1.0 + a * 0.34)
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

        // Inner voice-reactive luminous core flash
        var coreGrad = ctx.createRadialGradient(cx, cy, 0, cx, cy, baseR * (0.48 + a * 0.32))
        coreGrad.addColorStop(0.0, "rgba(255, 255, 255, " + (0.42 + a * 0.46).toFixed(3) + ")")
        coreGrad.addColorStop(0.5, "rgba(210, 235, 255, " + (0.14 + a * 0.22).toFixed(3) + ")")
        coreGrad.addColorStop(1.0, "rgba(255, 255, 255, 0.0)")
        ctx.fillStyle = coreGrad
        ctx.beginPath()
        ctx.arc(cx, cy, baseR * (0.48 + a * 0.32), 0, Math.PI * 2)
        ctx.fill()
      }

      ctx.globalCompositeOperation = "source-over"

      // 5. Crisp 3D glass specular highlight (top-left crescent)
      var specGrad = ctx.createRadialGradient(
        cx - baseR * 0.34, cy - baseR * 0.38, baseR * 0.04,
        cx - baseR * 0.22, cy - baseR * 0.26, baseR * 0.65
      )
      specGrad.addColorStop(0.0, "rgba(255, 255, 255, 0.56)")
      specGrad.addColorStop(0.45, "rgba(255, 255, 255, 0.13)")
      specGrad.addColorStop(1.0, "rgba(255, 255, 255, 0.0)")
      ctx.fillStyle = specGrad
      ctx.beginPath()
      ctx.arc(cx, cy, baseR, 0, Math.PI * 2)
      ctx.fill()

      ctx.restore()

      // 6. Delicate luminous sphere rim
      ctx.strokeStyle = orb.isLocal
        ? "rgba(120, 255, 215, " + (0.45 + a * 0.35).toFixed(3) + ")"
        : "rgba(215, 225, 255, " + (0.38 + (isLoading ? 0.28 : a * 0.40)).toFixed(3) + ")"
      ctx.lineWidth = 1.2
      ctx.beginPath()
      ctx.arc(cx, cy, baseR - 0.5, 0, Math.PI * 2)
      ctx.stroke()
    }
  }
}
