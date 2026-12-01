import QtQuick
import QtQuick.Shapes
import qs.Commons

// Floating Siri AI response bubble automatically positioned below the notch
// when auraResponseMode === "below" (the default).
// Pure, Apple-style minimal bubble: obsidian glass, subtle reactive rim & EdgeLight,
// compact source indicator, and crisp scrollable response typography.
Item {
  id: respIsland

  property var island: null
  property Item anchorIsland: null
  readonly property var aura: island ? island.aura : null
  readonly property bool active: !!(island && aura && aura.visible
    && island.auraResponseMode === "below"
    && aura.hasResponse)

  readonly property real targetW: island ? island.s(440) : 440
  readonly property real bodyH: Math.max(island ? island.s(26) : 26,
    Math.min(island ? island.s(210) : 210, bodyText.implicitHeight + (island ? island.s(4) : 4)))
  readonly property real targetH: active
    ? (island ? island.s(42) : 42) + bodyH
    : (island ? island.s(24) : 24)

  readonly property real targetY: anchorIsland
    ? (anchorIsland.y + anchorIsland.height + (island ? island.s(10) : 10))
    : (island ? island.s(64) : 64)

  x: island ? island.snap((parent.width - width) / 2) : 0
  y: island ? island.snap(active ? targetY : (targetY - island.s(14))) : 0
  width: island ? island.snap(targetW) : targetW
  height: island ? island.snap(targetH) : targetH
  opacity: active ? 1 : 0
  scale: active ? 1 : 0.92
  transformOrigin: Item.Top
  visible: opacity > 0.01

  Behavior on y { NumberAnimation { duration: Style.duration(220); easing.type: Easing.OutCubic } }
  Behavior on height { SpringAnimation { spring: 3.8; damping: 0.38; mass: 1.0; epsilon: 0.25 } }
  Behavior on opacity { NumberAnimation { duration: Style.duration(180); easing.type: Easing.OutCubic } }
  Behavior on scale { NumberAnimation { duration: Style.duration(220); easing.type: Easing.OutBack } }

  readonly property color stateTone: {
    if (!aura || !island) return "#38D9FF"
    if (aura.errorText.length > 0) return island.urgentColor
    if (aura.isLocal) return island.greenColor
    if (aura.mode === "tool") return island.orangeColor
    if (aura.mode === "speaking") return "#A855F7"
    return "#38D9FF"
  }

  readonly property real cornerR: island ? Math.min(island.s(24), height / 2) : 24

  Connections {
    target: respIsland.aura
    function onResponseTextChanged() {
      if (respIsland.active && respFlick.contentHeight > respFlick.height) {
        respFlick.contentY = Math.max(0, respFlick.contentHeight - respFlick.height)
      }
    }
  }

  // Obsidian bubble matching the notch with subtle iridescent border tint
  Shape {
    anchors.fill: parent
    preferredRendererType: Shape.CurveRenderer

    ShapePath {
      strokeColor: Qt.alpha(respIsland.stateTone, 0.34)
      strokeWidth: 1
      fillGradient: LinearGradient {
        x1: 0; y1: 0; x2: 0; y2: respIsland.height
        GradientStop { position: 0; color: island ? island.surfaceTop : "#0c0c10" }
        GradientStop { position: 1; color: island ? island.surfaceBottom : "#08080c" }
      }
      PathRectangle {
        x: 0.5; y: 0.5
        width: Math.max(0, respIsland.width - 1)
        height: Math.max(0, respIsland.height - 1)
        radius: Math.max(0, respIsland.cornerR - 0.5)
      }
    }
  }

  // Reactive bottom lip shimmer
  EdgeLight {
    readonly property real inset: Math.min(respIsland.cornerR, respIsland.height / 2) * 0.85 + (island ? island.s(6) : 6)
    x: island ? island.snap(inset) : inset
    width: Math.max(0, respIsland.width - inset * 2)
    height: Math.max(2, island ? island.snap(island.s(2)) : 2)
    y: island ? island.snap(respIsland.height - height - island.s(2)) : (respIsland.height - 4)
    tone: respIsland.stateTone
    level: respIsland.active ? Math.min(1.0, 0.72 + (aura ? aura.audioLevel * 0.28 : 0)) : 0.0
    progress: -1
    pulse: aura && (aura.mode === "thinking" || aura.mode === "tool" || aura.mode === "speaking")
    pulsePeriod: 1600
    sweepKey: aura ? Math.floor(aura.updatedMs / 1000) : 0
  }

  // Bubble content
  Item {
    anchors.fill: parent
    anchors.leftMargin: island ? island.s(18) : 18
    anchors.rightMargin: island ? island.s(18) : 18
    anchors.topMargin: island ? island.s(12) : 12
    anchors.bottomMargin: island ? island.s(14) : 14
    clip: true

    // Minimal Apple-style status whisper line (only when tool active or showing source)
    Row {
      id: statusRow
      width: parent.width
      height: island ? island.s(14) : 14
      spacing: island ? island.s(6) : 6

      Text {
        anchors.verticalCenter: parent.verticalCenter
        text: aura && aura.errorText.length > 0 ? "⚠ Erreur"
          : (aura && aura.isLocal ? "⚡ Local" : "✦ Aura")
        textFormat: Text.PlainText
        renderType: Text.NativeRendering
        font.family: island ? island.textFamily : "sans-serif"
        font.pixelSize: island ? island.f(10) : 10
        font.weight: Font.DemiBold
        color: respIsland.stateTone
      }

      Text {
        visible: aura && aura.toolActive && aura.toolBadge.length > 0
        anchors.verticalCenter: parent.verticalCenter
        text: aura ? ("· " + aura.toolBadge) : ""
        textFormat: Text.PlainText
        renderType: Text.NativeRendering
        font.family: island ? island.fontFamily : "sans-serif"
        font.pixelSize: island ? island.f(10) : 10
        color: island ? island.orangeColor : "#f59e0b"
        elide: Text.ElideRight
      }
    }

    // Crisp scrollable response body
    Flickable {
      id: respFlick
      anchors.top: statusRow.bottom
      anchors.topMargin: island ? island.s(5) : 5
      anchors.left: parent.left
      anchors.right: parent.right
      anchors.bottom: parent.bottom
      contentWidth: width
      contentHeight: bodyText.implicitHeight + (island ? island.s(4) : 4)
      clip: true
      boundsBehavior: Flickable.StopAtBounds

      Text {
        id: bodyText
        width: respFlick.width
        wrapMode: Text.Wrap
        textFormat: Text.PlainText
        renderType: Text.NativeRendering
        font.family: island ? island.textFamily : "sans-serif"
        font.pixelSize: island ? island.f(13.5) : 13.5
        lineHeight: 1.38
        color: aura && aura.errorText.length > 0
          ? (island ? island.urgentColor : "#ef4444")
          : (island ? island.fg : "#ececf1")
        text: {
          if (!aura) return ""
          if (aura.errorText.length > 0) return aura.errorText
          if (aura.responseText.length > 0) return aura.responseText
          if (aura.toolActive) return "Exécution en cours…"
          return ""
        }
      }
    }
  }
}
