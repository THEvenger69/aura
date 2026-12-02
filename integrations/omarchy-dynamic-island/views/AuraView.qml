import QtQuick
import qs.Commons

// Pure Apple Intelligence / Siri AI notch view.
// Giant centered voice-reactive Siri sphere filling the notch;
// invisible borderless typing/dictation that appears centered directly under the sphere
// ONLY when spoken or typed (no box, no placeholder, no blinking cursor when empty).
Item {
  id: view

  property var island: null
  readonly property var aura: island ? island.aura : null
  readonly property bool inlineResponses: island && island.auraResponseMode === "inside"
  readonly property bool showInlineBody: inlineResponses && aura && aura.hasContent
  readonly property string dictatedText: {
    if (!aura) return ""
    if (aura.partialTranscript.length > 0) return aura.partialTranscript + "…"
    return aura.transcript
  }
  readonly property bool hasVisibleText: promptInput.text.length > 0 || dictatedText.length > 0

  onVisibleChanged: {
    if (visible && aura) {
      Qt.callLater(function() { promptInput.forceActiveFocus() })
    } else if (island) {
      island.auraHasTypedText = false
    }
  }

  Connections {
    target: view.aura
    function onVisibleChanged() {
      if (view.aura && view.aura.visible) {
        promptInput.text = ""
        if (island) island.auraHasTypedText = false
        Qt.callLater(function() { promptInput.forceActiveFocus() })
      } else if (island) {
        island.auraHasTypedText = false
      }
    }
    function onResponseTextChanged() {
      if (view.showInlineBody && inlineFlick.contentHeight > inlineFlick.height) {
        inlineFlick.contentY = Math.max(0, inlineFlick.contentHeight - inlineFlick.height)
      }
    }
  }

  // Swallow clicks so clicking the notch keeps focus without collapsing Aura
  MouseArea {
    anchors.fill: parent
    acceptedButtons: Qt.LeftButton | Qt.RightButton | Qt.MiddleButton
    onClicked: promptInput.forceActiveFocus()
  }

  Column {
    anchors.fill: parent
    anchors.leftMargin: island.s(14)
    anchors.rightMargin: island.s(14)
    anchors.topMargin: island.s(6)
    anchors.bottomMargin: island.s(8)
    spacing: island.s(2)

    // ================================================================
    // GIANT CENTERED SIRI SPHERE (occupies the whole notch)
    // ================================================================
    Item {
      width: parent.width
      height: island.s(124)

      SiriOrb {
        id: siriSphere
        anchors.centerIn: parent
        width: island.s(148)
        height: island.s(148)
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
    }

    // ================================================================
    // INVISIBLE-UNTIL-ACTIVE TEXT DIRECTLY UNDER THE SPHERE
    // ================================================================
    Item {
      width: parent.width
      height: view.hasVisibleText ? island.s(26) : 1
      clip: true

      Behavior on height { NumberAnimation { duration: Style.duration(180); easing.type: Easing.OutCubic } }

      // Dictated text appearing centered right below the Siri sphere
      Text {
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        visible: promptInput.text.length === 0 && view.dictatedText.length > 0
        horizontalAlignment: Text.AlignHCenter
        elide: Text.ElideLeft
        textFormat: Text.PlainText
        renderType: Text.NativeRendering
        font.family: island.textFamily
        font.pixelSize: island.f(13.5)
        font.weight: Font.Medium
        color: island.fg
        text: view.dictatedText
        opacity: visible ? 1 : 0
        Behavior on opacity { NumberAnimation { duration: Style.duration(150) } }
      }

      // Completely hidden TextInput when empty (no cursor, no frame, no hint);
      // reveals centered text seamlessly the moment the user types
      TextInput {
        id: promptInput
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        horizontalAlignment: Text.AlignHCenter
        color: island.fg
        selectionColor: Qt.alpha(island.accentColor, 0.35)
        selectedTextColor: island.fg
        font.family: island.textFamily
        font.pixelSize: island.f(13.5)
        font.weight: Font.Medium
        cursorVisible: text.length > 0
        clip: true
        selectByMouse: true
        onTextChanged: {
          if (island) island.auraHasTypedText = text.length > 0
        }
        onTextEdited: {
          if (aura && aura.mode === "listening" && text.length > 0) {
            aura.typing()
          }
        }
        onAccepted: {
          var q = text.trim()
          if (q.length > 0 && aura) {
            text = ""
            if (island) island.auraHasTypedText = false
            aura.submit(q)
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
