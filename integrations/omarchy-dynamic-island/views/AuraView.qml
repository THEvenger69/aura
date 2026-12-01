import QtQuick
import qs.Commons

// Pure Apple Intelligence / Siri AI notch experience.
// Zero configuration buttons when summoned: only the voice-reactive Siri sphere
// and borderless text appearing directly on the obsidian notch.
// Responses appear automatically in the floating Siri bubble below the notch
// (or inline if the user explicitly switched modes in the Aura tab).
Item {
  id: view

  property var island: null
  readonly property var aura: island ? island.aura : null
  readonly property bool inlineResponses: island && island.auraResponseMode === "inside"
  readonly property bool showInlineBody: inlineResponses && aura && aura.hasContent

  onVisibleChanged: {
    if (visible && aura) {
      Qt.callLater(function() { promptInput.forceActiveFocus() })
    }
  }

  Connections {
    target: view.aura
    function onVisibleChanged() {
      if (view.aura && view.aura.visible) {
        promptInput.text = ""
        Qt.callLater(function() { promptInput.forceActiveFocus() })
      }
    }
    function onResponseTextChanged() {
      if (view.showInlineBody && inlineFlick.contentHeight > inlineFlick.height) {
        inlineFlick.contentY = Math.max(0, inlineFlick.contentHeight - inlineFlick.height)
      }
    }
  }

  readonly property color stateTone: {
    if (!aura || !island) return "#38D9FF"
    if (aura.errorText.length > 0) return island.urgentColor
    if (aura.isLocal) return island.greenColor
    if (aura.mode === "listening") return "#38D9FF"
    if (aura.mode === "tool") return island.orangeColor
    if (aura.mode === "speaking") return "#A855F7"
    return island.accentColor
  }

  // Swallow clicks so clicking the notch focuses typing without collapsing Aura
  MouseArea {
    anchors.fill: parent
    acceptedButtons: Qt.LeftButton | Qt.RightButton | Qt.MiddleButton
    onClicked: promptInput.forceActiveFocus()
  }

  Column {
    anchors.fill: parent
    anchors.leftMargin: island.s(12)
    anchors.rightMargin: island.s(16)
    anchors.topMargin: island.s(7)
    anchors.bottomMargin: island.s(7)
    spacing: island.s(8)

    // ================================================================
    // PURE SIRI NOTCH ROW: Reactive Siri Sphere + Borderless Floating Text
    // ================================================================
    Item {
      width: parent.width
      height: island.s(38)

      // Voice-reactive 3D Siri plasma sphere (click to finalize/toggle voice)
      SiriOrb {
        id: siriSphere
        anchors.left: parent.left
        anchors.verticalCenter: parent.verticalCenter
        width: island.s(38)
        height: island.s(38)
        audioLevel: aura ? aura.audioLevel : 0.0
        mode: aura ? aura.mode : "listening"
        isLocal: aura ? aura.isLocal : false
        animated: view.visible

        MouseArea {
          anchors.fill: parent
          cursorShape: Qt.PointingHandCursor
          onClicked: if (aura) aura.toggleVoice()
        }
      }

      // Borderless floating text directly on the notch (no box, no frame!)
      Item {
        anchors.left: siriSphere.right
        anchors.leftMargin: island.s(10)
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        height: island.s(30)

        // Live dictated text or subtle Apple-style prompt appearing directly on the notch
        Text {
          id: floatingCaption
          anchors.left: parent.left
          anchors.right: parent.right
          anchors.verticalCenter: parent.verticalCenter
          visible: promptInput.text.length === 0
          elide: Text.ElideLeft
          textFormat: Text.PlainText
          renderType: Text.NativeRendering
          font.family: island.textFamily
          font.pixelSize: island.f(13.5)
          font.weight: (aura && (aura.partialTranscript.length > 0 || aura.transcript.length > 0))
            ? Font.Medium : Font.Normal
          color: {
            if (!aura) return island.fgDim
            if (aura.partialTranscript.length > 0 || aura.transcript.length > 0) return island.fg
            return island.fgDim
          }
          text: {
            if (!aura) return "Parlez ou écrivez…"
            if (aura.partialTranscript.length > 0) return aura.partialTranscript + "…"
            if (aura.transcript.length > 0) return aura.transcript
            if (aura.mode === "listening") return "Je vous écoute…"
            return "Demander à Aura…"
          }

          Behavior on opacity { NumberAnimation { duration: Style.duration(140) } }
        }

        // Completely borderless TextInput: typing appears directly on the notch
        TextInput {
          id: promptInput
          anchors.left: parent.left
          anchors.right: parent.right
          anchors.verticalCenter: parent.verticalCenter
          color: island.fg
          selectionColor: Qt.alpha(island.accentColor, 0.35)
          selectedTextColor: island.fg
          font.family: island.textFamily
          font.pixelSize: island.f(13.5)
          font.weight: Font.Medium
          clip: true
          selectByMouse: true
          onTextEdited: {
            if (aura && aura.mode === "listening" && text.length > 0) {
              aura.typing()
            }
          }
          onAccepted: {
            var q = text.trim()
            if (q.length > 0 && aura) {
              text = ""
              aura.submit(q)
            }
          }
        }
      }
    }

    // ================================================================
    // OPTIONAL INLINE RESPONSE (only if user explicitly chose "Dans le notch")
    // ================================================================
    Column {
      visible: view.showInlineBody
      width: parent.width
      spacing: island.s(6)

      Rectangle {
        width: parent.width
        height: 1
        color: Qt.alpha(island.fg, 0.08)
      }

      Flickable {
        id: inlineFlick
        width: parent.width
        height: Math.max(island.s(42), Math.min(island.s(160), responseTextItem.implicitHeight + island.s(6)))
        contentWidth: width
        contentHeight: responseTextItem.implicitHeight + island.s(4)
        clip: true
        boundsBehavior: Flickable.StopAtBounds

        Text {
          id: responseTextItem
          width: inlineFlick.width
          wrapMode: Text.Wrap
          textFormat: Text.PlainText
          renderType: Text.NativeRendering
          font.family: island.textFamily
          font.pixelSize: island.f(12.5)
          lineHeight: 1.32
          color: aura && aura.errorText.length > 0 ? island.urgentColor : island.fg
          text: {
            if (!aura) return ""
            if (aura.errorText.length > 0) return aura.errorText
            if (aura.responseText.length > 0) return aura.responseText
            if (aura.toolActive) return aura.toolBadge || "Exécution en cours…"
            return "Réflexion en cours…"
          }
        }
      }
    }
  }
}
