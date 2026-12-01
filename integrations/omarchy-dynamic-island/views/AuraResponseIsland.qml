import QtQuick
import QtQuick.Shapes
import qs.Commons

// Secondary floating island positioned directly below omarchy-dynamic-island
// when auraResponseMode === "below". Visually identical to the main island
// (surfaceTop/surfaceBottom gradient, 1px rim, rounded capsule, EdgeLight).
Item {
  id: respIsland

  property var island: null
  property Item anchorIsland: null
  readonly property var aura: island ? island.aura : null
  readonly property bool active: !!(island && aura && aura.visible
    && island.auraResponseMode === "below"
    && aura.hasContent)

  readonly property real targetW: island ? island.s(540) : 540
  readonly property real bodyH: Math.max(island ? island.s(36) : 36,
    Math.min(island ? island.s(190) : 190, bodyText.implicitHeight + (island ? island.s(6) : 6)))
  readonly property real targetH: active
    ? (island ? island.s(50) : 50) + bodyH
    : (island ? island.s(28) : 28)

  readonly property real targetY: anchorIsland
    ? (anchorIsland.y + anchorIsland.height + (island ? island.s(10) : 10))
    : (island ? island.s(96) : 96)

  x: island ? island.snap((parent.width - width) / 2) : 0
  y: island ? island.snap(active ? targetY : (targetY - island.s(12))) : 0
  width: island ? island.snap(targetW) : targetW
  height: island ? island.snap(targetH) : targetH
  opacity: active ? 1 : 0
  scale: active ? 1 : 0.94
  transformOrigin: Item.Top
  visible: opacity > 0.01

  Behavior on y { NumberAnimation { duration: Style.duration(220); easing.type: Easing.OutCubic } }
  Behavior on height { SpringAnimation { spring: 3.6; damping: 0.36; mass: 1.0; epsilon: 0.25 } }
  Behavior on opacity { NumberAnimation { duration: Style.duration(180); easing.type: Easing.OutCubic } }
  Behavior on scale { NumberAnimation { duration: Style.duration(220); easing.type: Easing.OutCubic } }

  readonly property color stateTone: {
    if (!aura || !island) return "#4B9EFF"
    if (aura.errorText.length > 0) return island.urgentColor
    if (aura.isLocal) return island.greenColor
    if (aura.mode === "tool") return island.orangeColor
    if (aura.mode === "speaking") return "#A855F7"
    return island.accentColor
  }

  readonly property real cornerR: island ? Math.min(island.s(26), height / 2) : 26

  Connections {
    target: respIsland.aura
    function onResponseTextChanged() {
      if (respIsland.active && respFlick.contentHeight > respFlick.height) {
        respFlick.contentY = Math.max(0, respFlick.contentHeight - respFlick.height)
      }
    }
  }

  // Exact same capsule Shape + gradient + 1px rim as the main Dynamic Island
  Shape {
    anchors.fill: parent
    preferredRendererType: Shape.CurveRenderer

    ShapePath {
      strokeColor: island ? island.rim : "#22ffffff"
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

  // Matching bottom status lip light
  EdgeLight {
    readonly property real inset: Math.min(respIsland.cornerR, respIsland.height / 2) * 0.85 + (island ? island.s(6) : 6)
    x: island ? island.snap(inset) : inset
    width: Math.max(0, respIsland.width - inset * 2)
    height: Math.max(2, island ? island.snap(island.s(2)) : 2)
    y: island ? island.snap(respIsland.height - height - island.s(2)) : (respIsland.height - 4)
    tone: respIsland.stateTone
    level: respIsland.active ? 0.85 : 0.0
    progress: -1
    pulse: aura && (aura.mode === "thinking" || aura.mode === "tool" || aura.mode === "speaking")
    pulsePeriod: 1800
    sweepKey: aura ? Math.floor(aura.updatedMs / 1000) : 0
  }

  // Content area (clipped inside rounded bounds)
  Item {
    anchors.fill: parent
    anchors.leftMargin: island ? island.s(16) : 16
    anchors.rightMargin: island ? island.s(16) : 16
    anchors.topMargin: island ? island.s(12) : 12
    anchors.bottomMargin: island ? island.s(12) : 12
    clip: true

    // Header row: source badge + transcript + tool badge + quick "move inside" button
    Item {
      id: respHeader
      width: parent.width
      height: island ? island.s(20) : 20

      Row {
        anchors.left: parent.left
        anchors.right: moveInsideBtn.left
        anchors.rightMargin: island ? island.s(8) : 8
        anchors.verticalCenter: parent.verticalCenter
        spacing: island ? island.s(7) : 7

        Rectangle {
          height: island ? island.s(18) : 18
          width: sourceLbl.implicitWidth + (island ? island.s(10) : 10)
          radius: height / 2
          color: Qt.alpha(respIsland.stateTone, 0.16)
          border.width: 1
          border.color: Qt.alpha(respIsland.stateTone, 0.45)

          Text {
            id: sourceLbl
            anchors.centerIn: parent
            text: aura && aura.errorText.length > 0 ? "⚠ Erreur"
              : (aura && aura.isLocal ? "⚡ Local" : "✦ Gemini 4")
            textFormat: Text.PlainText
            renderType: Text.NativeRendering
            font.family: island ? island.textFamily : "sans-serif"
            font.pixelSize: island ? island.f(9.5) : 9.5
            font.weight: Font.DemiBold
            color: respIsland.stateTone
          }
        }

        Text {
          visible: aura && aura.toolActive && aura.toolBadge.length > 0
          anchors.verticalCenter: parent.verticalCenter
          text: aura ? ("⚙ " + aura.toolBadge) : ""
          textFormat: Text.PlainText
          renderType: Text.NativeRendering
          font.family: island ? island.fontFamily : "sans-serif"
          font.pixelSize: island ? island.f(10.5) : 10.5
          color: island ? island.orangeColor : "#f59e0b"
          elide: Text.ElideRight
        }

        Text {
          visible: aura && aura.transcript.length > 0 && !(aura.toolActive && aura.toolBadge.length > 0)
          anchors.verticalCenter: parent.verticalCenter
          width: Math.min(implicitWidth, respHeader.width - (island ? island.s(170) : 170))
          text: aura ? ("« " + aura.transcript + " »") : ""
          textFormat: Text.PlainText
          renderType: Text.NativeRendering
          font.family: island ? island.textFamily : "sans-serif"
          font.pixelSize: island ? island.f(11) : 11
          font.italic: true
          color: island ? island.fgDim : "#888888"
          elide: Text.ElideRight
        }
      }

      // Quick button to dock response back inside the main island
      Rectangle {
        id: moveInsideBtn
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        height: island ? island.s(20) : 20
        width: dockBackLbl.implicitWidth + (island ? island.s(12) : 12)
        radius: height / 2
        color: dockBackMa.containsMouse
          ? Qt.alpha(island.accentColor, 0.22)
          : Qt.alpha(island.fg, 0.06)
        border.width: 1
        border.color: dockBackMa.containsMouse
          ? Qt.alpha(island.accentColor, 0.6)
          : Qt.alpha(island.fg, 0.10)

        Text {
          id: dockBackLbl
          anchors.centerIn: parent
          text: "󰍉 Dans l'îlot"
          textFormat: Text.PlainText
          renderType: Text.NativeRendering
          font.family: island ? island.textFamily : "sans-serif"
          font.pixelSize: island ? island.f(9.5) : 9.5
          color: dockBackMa.containsMouse ? island.fg : island.fgDim
        }

        MouseArea {
          id: dockBackMa
          anchors.fill: parent
          hoverEnabled: true
          cursorShape: Qt.PointingHandCursor
          onClicked: if (island) island.setAuraResponseMode("inside")
        }
      }
    }

    // Hairline divider
    Rectangle {
      id: respDivider
      anchors.top: respHeader.bottom
      anchors.topMargin: island ? island.s(6) : 6
      width: parent.width
      height: 1
      color: island ? Qt.alpha(island.fg, 0.08) : "#14ffffff"
    }

    // Scrollable response text
    Flickable {
      id: respFlick
      anchors.top: respDivider.bottom
      anchors.topMargin: island ? island.s(6) : 6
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
        font.pixelSize: island ? island.f(13) : 13
        lineHeight: 1.35
        color: aura && aura.errorText.length > 0
          ? (island ? island.urgentColor : "#ef4444")
          : (island ? island.fg : "#ececf1")
        text: {
          if (!aura) return ""
          if (aura.errorText.length > 0) return aura.errorText
          if (aura.responseText.length > 0) return aura.responseText
          if (aura.toolActive) return "Exécution en cours…"
          return "Réflexion en cours…"
        }
      }
    }
  }
}
