import QtQuick
import qs.Commons

// Aura voice/text dictation bar integrated inside omarchy-dynamic-island.
// Displays live voice indicator & dictation/input bar, option buttons,
// the dynamic response-placement switch ("Dans l'îlot" vs "Îlot dessous"),
// optional quick local actions drawer, and inline response when mode === "inside".
Item {
  id: view

  property var island: null
  readonly property var aura: island ? island.aura : null
  readonly property bool inlineResponses: island && island.auraResponseMode === "inside"
  readonly property bool showInlineBody: inlineResponses && aura && aura.hasContent
  readonly property bool showQuickDrawer: island && island.auraQuickActionsOpen
  property string quickTab: "apps" // "apps" | "linux"
  readonly property int padX: island ? island.s(14) : 14
  readonly property int padY: island ? island.s(10) : 10

  // Focus text input whenever Aura becomes visible in text mode (or user clicks input)
  onVisibleChanged: {
    if (visible && aura && !aura.voiceMode) {
      Qt.callLater(function() { promptInput.forceActiveFocus() })
    }
  }

  Connections {
    target: view.aura
    function onVisibleChanged() {
      if (view.aura && view.aura.visible) {
        promptInput.text = ""
        if (!view.aura.voiceMode) {
          Qt.callLater(function() { promptInput.forceActiveFocus() })
        }
      }
    }
    function onResponseTextChanged() {
      if (view.showInlineBody && inlineFlick.contentHeight > inlineFlick.height) {
        inlineFlick.contentY = Math.max(0, inlineFlick.contentHeight - inlineFlick.height)
      }
    }
  }

  readonly property color stateTone: {
    if (!aura) return island.accentColor
    if (aura.errorText.length > 0) return island.urgentColor
    if (aura.isLocal) return island.greenColor
    if (aura.mode === "listening") return "#38D9FF"
    if (aura.mode === "tool") return island.orangeColor
    if (aura.mode === "speaking") return "#A855F7"
    return island.accentColor
  }

  // Swallow background clicks so clicking inside the Aura bar doesn't collapse the island
  MouseArea {
    anchors.fill: parent
    acceptedButtons: Qt.LeftButton | Qt.RightButton | Qt.MiddleButton
    onClicked: {}
  }

  Column {
    id: mainCol
    anchors.fill: parent
    anchors.leftMargin: view.padX
    anchors.rightMargin: view.padX
    anchors.topMargin: view.padY
    anchors.bottomMargin: view.padY
    spacing: island.s(8)

    // ================================================================
    // ROW 1: Dictation / Input Bar (Orb + Live Dictated Text / Input + Close)
    // ================================================================
    Item {
      id: inputRow
      width: parent.width
      height: island.s(32)

      // Reactive Siri-style orb / audio pulse button (click to toggle voice or finish dictation)
      Rectangle {
        id: orbBtn
        anchors.left: parent.left
        anchors.verticalCenter: parent.verticalCenter
        width: island.s(28)
        height: width
        radius: width / 2
        color: Qt.alpha(view.stateTone, aura && aura.mode === "listening" ? 0.24 : 0.16)
        border.width: 1.5
        border.color: Qt.alpha(view.stateTone, 0.85)
        scale: 1.0 + (aura ? aura.audioLevel * 0.18 : 0)

        Behavior on scale { NumberAnimation { duration: 75; easing.type: Easing.OutCubic } }
        Behavior on border.color { ColorAnimation { duration: Style.duration(180) } }

        // Inner pulsing core / equalizer bars when listening
        Row {
          anchors.centerIn: parent
          spacing: island.s(2)
          visible: aura && aura.mode === "listening"

          Repeater {
            model: 3
            Rectangle {
              required property int index
              width: Math.max(2, island.s(2.5))
              height: Math.max(island.s(4), Math.min(island.s(15),
                island.s(5 + (index === 1 ? 4 : 1)) + (aura ? aura.audioLevel * island.s(12) * (index === 1 ? 1.15 : 0.85) : 0)))
              radius: width / 2
              color: view.stateTone
              anchors.verticalCenter: parent.verticalCenter
              Behavior on height { NumberAnimation { duration: 70; easing.type: Easing.OutCubic } }
            }
          }
        }

        Text {
          anchors.centerIn: parent
          visible: !(aura && aura.mode === "listening")
          text: aura && aura.isLocal ? "⚡" : "✦"
          textFormat: Text.PlainText
          renderType: Text.NativeRendering
          font.family: island.fontFamily
          font.pixelSize: island.f(12)
          color: view.stateTone
        }

        MouseArea {
          anchors.fill: parent
          cursorShape: Qt.PointingHandCursor
          onClicked: if (aura) aura.toggleVoice()
        }
      }

      // Dictation & Text Input Pill
      Rectangle {
        id: inputPill
        anchors.left: orbBtn.right
        anchors.leftMargin: island.s(8)
        anchors.right: closeBtn.left
        anchors.rightMargin: island.s(8)
        anchors.verticalCenter: parent.verticalCenter
        height: island.s(30)
        radius: height / 2
        color: Qt.alpha(island.fg, promptInput.activeFocus ? 0.10 : 0.06)
        border.width: 1
        border.color: promptInput.activeFocus
          ? Qt.alpha(view.stateTone, 0.7)
          : Qt.alpha(island.fg, 0.10)

        Behavior on border.color { ColorAnimation { duration: Style.duration(150) } }

        // Placeholder or live dictated text when input is empty
        Text {
          id: dictationPlaceholder
          anchors.left: parent.left
          anchors.right: sendBtn.visible ? sendBtn.left : parent.right
          anchors.leftMargin: island.s(11)
          anchors.rightMargin: island.s(8)
          anchors.verticalCenter: parent.verticalCenter
          visible: promptInput.text.length === 0
          elide: Text.ElideRight
          textFormat: Text.PlainText
          renderType: Text.NativeRendering
          font.family: island.textFamily
          font.pixelSize: island.f(12.5)
          font.italic: aura && aura.partialTranscript.length > 0
          color: aura && aura.partialTranscript.length > 0
            ? island.fg
            : (aura && aura.transcript.length > 0 && !view.inlineResponses ? island.fg : island.fgDim)
          text: {
            if (!aura) return "Demander à Aura…"
            if (aura.partialTranscript.length > 0) return "« " + aura.partialTranscript + "… »"
            if (aura.mode === "listening") return aura.statusText || "Écoute en cours… parlez ou écrivez"
            if (aura.transcript.length > 0) return "« " + aura.transcript + " »"
            return aura.statusText || "Demander à Aura…"
          }
        }

        TextInput {
          id: promptInput
          anchors.left: parent.left
          anchors.right: sendBtn.visible ? sendBtn.left : parent.right
          anchors.leftMargin: island.s(11)
          anchors.rightMargin: island.s(8)
          anchors.verticalCenter: parent.verticalCenter
          color: island.fg
          selectionColor: Qt.alpha(island.accentColor, 0.35)
          selectedTextColor: island.fg
          font.family: island.textFamily
          font.pixelSize: island.f(12.5)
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

        // Send button (appears when user has typed text)
        Rectangle {
          id: sendBtn
          visible: promptInput.text.trim().length > 0
          anchors.right: parent.right
          anchors.rightMargin: island.s(4)
          anchors.verticalCenter: parent.verticalCenter
          width: island.s(22)
          height: island.s(22)
          radius: width / 2
          color: island.accentColor

          Text {
            anchors.centerIn: parent
            text: "󰁝"
            textFormat: Text.PlainText
            renderType: Text.NativeRendering
            font.family: island.fontFamily
            font.pixelSize: island.f(11)
            color: island.surface
          }

          MouseArea {
            anchors.fill: parent
            cursorShape: Qt.PointingHandCursor
            onClicked: promptInput.accepted()
          }
        }
      }

      // Close / Hide Aura button
      Rectangle {
        id: closeBtn
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        width: island.s(26)
        height: island.s(26)
        radius: width / 2
        color: closeMa.containsMouse ? Qt.alpha(island.urgentColor, 0.22) : Qt.alpha(island.fg, 0.06)
        border.width: 1
        border.color: closeMa.containsMouse ? Qt.alpha(island.urgentColor, 0.5) : Qt.alpha(island.fg, 0.08)

        Text {
          anchors.centerIn: parent
          text: "✕"
          textFormat: Text.PlainText
          renderType: Text.NativeRendering
          font.family: island.fontFamily
          font.pixelSize: island.f(10.5)
          color: closeMa.containsMouse ? island.urgentColor : island.fgDim
        }

        MouseArea {
          id: closeMa
          anchors.fill: parent
          hoverEnabled: true
          cursorShape: Qt.PointingHandCursor
          onClicked: if (aura) aura.hide()
        }
      }
    }

    // ================================================================
    // ROW 2: Option Buttons + Dynamic Response Placement Switch
    // ================================================================
    Item {
      id: optionsRow
      width: parent.width
      height: island.s(26)

      // Left side: Option buttons (Quick Actions, Model, TTS, Wake-word, New Chat, Mute warning)
      Row {
        id: leftOpts
        anchors.left: parent.left
        anchors.verticalCenter: parent.verticalCenter
        spacing: island.s(5)

        // Quick Local Actions toggle (⚡)
        AuraChipButton {
          island: view.island
          label: "⚡"
          active: view.showQuickDrawer
          tone: island.greenColor
          onClicked: island.auraQuickActionsOpen = !island.auraQuickActionsOpen
        }

        // Model tier cycle (H4 · Low / Med / High)
        AuraChipButton {
          island: view.island
          label: aura ? aura.modelLabel : "H4 · Low"
          active: false
          tone: island.accentColor
          onClicked: if (aura) aura.cycleModel()
        }

        // TTS toggle (🔊 / 🔇)
        AuraChipButton {
          island: view.island
          label: aura && aura.ttsEnabled ? "󰕾" : "󰝟"
          active: aura ? aura.ttsEnabled : true
          tone: island.accentColor
          onClicked: if (aura) aura.toggleTts()
        }

        // Wake-word toggle ("Hey Aura")
        AuraChipButton {
          island: view.island
          label: aura && aura.wakeWordEnabled ? "󰍬 Hey" : "󰍭 Off"
          active: aura ? aura.wakeWordEnabled : true
          tone: "#38D9FF"
          onClicked: if (aura) aura.toggleWakeWord()
        }

        // New conversation (↺)
        AuraChipButton {
          island: view.island
          label: "↺"
          active: false
          tone: island.fgDim
          onClicked: if (aura) aura.newChat()
        }

        // Audio mute warning chip (only when muted)
        AuraChipButton {
          visible: aura && aura.muteWarning.length > 0
          island: view.island
          label: "󰝟 Muet"
          active: true
          tone: island.orangeColor
          onClicked: if (aura) aura.unmute()
        }
      }

      // Right side: FUNCTIONAL DYNAMIC SWITCH ("Dans l'îlot" ⇄ "Îlot dessous")
      Rectangle {
        id: modeSwitch
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        height: island.s(24)
        width: switchRow.implicitWidth + island.s(4)
        radius: height / 2
        color: Qt.alpha(island.fg, 0.06)
        border.width: 1
        border.color: Qt.alpha(island.fg, 0.12)

        // Sliding active highlight pill
        Rectangle {
          id: switchThumb
          y: island.s(2)
          height: parent.height - island.s(4)
          radius: height / 2
          x: view.inlineResponses ? island.s(2) : (insideBtn.width + island.s(2))
          width: view.inlineResponses ? insideBtn.width : belowBtn.width
          color: Qt.alpha(island.accentColor, 0.28)
          border.width: 1
          border.color: Qt.alpha(island.accentColor, 0.72)

          Behavior on x { NumberAnimation { duration: Style.duration(200); easing.type: Easing.OutCubic } }
          Behavior on width { NumberAnimation { duration: Style.duration(200); easing.type: Easing.OutCubic } }
        }

        Row {
          id: switchRow
          anchors.centerIn: parent
          spacing: 0

          Item {
            id: insideBtn
            height: modeSwitch.height - island.s(4)
            width: insideLbl.implicitWidth + island.s(14)

            Text {
              id: insideLbl
              anchors.centerIn: parent
              text: "󰍉 Îlot"
              textFormat: Text.PlainText
              renderType: Text.NativeRendering
              font.family: island.textFamily
              font.pixelSize: island.f(10.5)
              font.weight: view.inlineResponses ? Font.DemiBold : Font.Normal
              color: view.inlineResponses ? island.fg : island.fgDim
            }

            MouseArea {
              anchors.fill: parent
              cursorShape: Qt.PointingHandCursor
              onClicked: island.setAuraResponseMode("inside")
            }
          }

          Item {
            id: belowBtn
            height: modeSwitch.height - island.s(4)
            width: belowLbl.implicitWidth + island.s(14)

            Text {
              id: belowLbl
              anchors.centerIn: parent
              text: "󰔀 Dessous"
              textFormat: Text.PlainText
              renderType: Text.NativeRendering
              font.family: island.textFamily
              font.pixelSize: island.f(10.5)
              font.weight: !view.inlineResponses ? Font.DemiBold : Font.Normal
              color: !view.inlineResponses ? island.fg : island.fgDim
            }

            MouseArea {
              anchors.fill: parent
              cursorShape: Qt.PointingHandCursor
              onClicked: island.setAuraResponseMode("below")
            }
          }
        }
      }
    }

    // ================================================================
    // OPTIONAL QUICK COMMANDS PANEL (Apps + Linux commands, zero AI)
    // ================================================================
    Rectangle {
      id: quickDrawer
      visible: view.showQuickDrawer
      width: parent.width
      height: island.s(96)
      radius: island.s(12)
      color: Qt.alpha(island.fg, 0.04)
      border.width: 1
      border.color: Qt.alpha(island.fg, 0.08)

      Column {
        anchors.fill: parent
        anchors.margins: island.s(7)
        spacing: island.s(6)

        // Tab bar: Apps vs Linux & Système
        Item {
          width: parent.width
          height: island.s(22)

          Row {
            anchors.left: parent.left
            anchors.verticalCenter: parent.verticalCenter
            spacing: island.s(5)

            AuraChipButton {
              island: view.island
              label: "󰀻 Apps"
              active: view.quickTab === "apps"
              tone: island.greenColor
              onClicked: view.quickTab = "apps"
            }

            AuraChipButton {
              island: view.island
              label: "󰆍 Linux & Système"
              active: view.quickTab === "linux"
              tone: island.accentColor
              onClicked: view.quickTab = "linux"
            }
          }

          Text {
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            text: "⚡ Sans IA"
            textFormat: Text.PlainText
            renderType: Text.NativeRendering
            font.family: island.textFamily
            font.pixelSize: island.f(9.5)
            color: island.greenColor
          }
        }

        // Apps grid (zero AI)
        Flow {
          visible: view.quickTab === "apps"
          width: parent.width
          spacing: island.s(5)

          Repeater {
            model: [
              { key: "browser", label: "󰖟 Navigateur" },
              { key: "terminal", label: "󰆍 Terminal" },
              { key: "files", label: "󰉋 Fichiers" },
              { key: "antigravity", label: "✦ Antigravity" },
              { key: "code", label: "󰨞 VS Code" },
              { key: "discord", label: "󰙯 Discord" },
              { key: "deezer", label: "󰝚 Deezer" },
              { key: "obs", label: "󰕧 OBS" },
              { key: "btop", label: "󰄪 btop" },
              { key: "downloads", label: "󰇚 Téléch." },
              { key: "app:localsend", label: "󰚝 LocalSend" }
            ]

            AuraChipButton {
              required property var modelData
              island: view.island
              label: modelData.label
              active: false
              tone: island.greenColor
              onClicked: if (aura) aura.triggerLocal(modelData.key)
            }
          }
        }

        // Basic Linux & system commands grid (zero AI)
        Flow {
          visible: view.quickTab === "linux"
          width: parent.width
          spacing: island.s(5)

          Repeater {
            model: [
              { key: "ip", label: "󰩟 IP" },
              { key: "disk", label: "󰋊 Disque" },
              { key: "ram", label: "󰍛 RAM/CPU" },
              { key: "uptime", label: "󰅐 Uptime" },
              { key: "top", label: "󰒍 Top CPU" },
              { key: "ping", label: "󰖩 Ping" },
              { key: "update", label: "󰏗 MAJ" },
              { key: "screenshot", label: "󰹑 Capture" },
              { key: "nightlight", label: "󰖔 Nuit" },
              { key: "vol-down", label: "󰖀 Vol-" },
              { key: "vol-up", label: "󰕾 Vol+" },
              { key: "suspend", label: "󰒲 Veille" },
              { key: "lock", label: "󰌾 Lock" }
            ]

            AuraChipButton {
              required property var modelData
              island: view.island
              label: modelData.label
              active: false
              tone: island.accentColor
              onClicked: if (aura) aura.triggerLocal(modelData.key)
            }
          }
        }
      }
    }

    // ================================================================
    // INLINE RESPONSE AREA (ONLY when auraResponseMode === "inside")
    // ================================================================
    Column {
      id: inlineArea
      visible: view.showInlineBody
      width: parent.width
      spacing: island.s(6)

      // Subtle hairline separator
      Rectangle {
        width: parent.width
        height: 1
        color: Qt.alpha(island.fg, 0.08)
      }

      // Source & tool status header
      Item {
        width: parent.width
        height: island.s(18)

        Row {
          anchors.left: parent.left
          anchors.verticalCenter: parent.verticalCenter
          spacing: island.s(6)

          Rectangle {
            height: island.s(16)
            width: badgeText.implicitWidth + island.s(10)
            radius: height / 2
            color: Qt.alpha(view.stateTone, 0.16)
            border.width: 1
            border.color: Qt.alpha(view.stateTone, 0.45)

            Text {
              id: badgeText
              anchors.centerIn: parent
              text: aura && aura.errorText.length > 0 ? "⚠ Erreur"
                : (aura && aura.isLocal ? "⚡ Local" : "✦ Gemini 4")
              textFormat: Text.PlainText
              renderType: Text.NativeRendering
              font.family: island.textFamily
              font.pixelSize: island.f(9.5)
              font.weight: Font.DemiBold
              color: view.stateTone
            }
          }

          Text {
            visible: aura && aura.toolActive && aura.toolBadge.length > 0
            anchors.verticalCenter: parent.verticalCenter
            text: aura ? ("⚙ " + aura.toolBadge) : ""
            textFormat: Text.PlainText
            renderType: Text.NativeRendering
            font.family: island.fontFamily
            font.pixelSize: island.f(10)
            color: island.orangeColor
            elide: Text.ElideRight
          }
        }

        Text {
          anchors.right: parent.right
          anchors.verticalCenter: parent.verticalCenter
          text: aura && aura.statusText ? aura.statusText : ""
          textFormat: Text.PlainText
          renderType: Text.NativeRendering
          font.family: island.textFamily
          font.pixelSize: island.f(10)
          color: island.fgDim
        }
      }

      // Scrollable response body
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
            if (aura.toolActive) return "Exécution en cours…"
            if (aura.transcript.length > 0) return "Réflexion en cours…"
            return ""
          }
        }
      }
    }
  }

  // Compact reusable chip button matching omarchy-dynamic-island styling
  component AuraChipButton: Rectangle {
    id: chip
    property var island: null
    property string label: ""
    property bool active: false
    property color tone: island ? island.accentColor : "#4B9EFF"
    signal clicked()

    height: island ? island.s(22) : 22
    width: chipText.implicitWidth + (island ? island.s(12) : 12)
    radius: height / 2
    color: active
      ? Qt.alpha(tone, 0.22)
      : (chipMa.containsMouse ? Qt.alpha(island.fg, 0.12) : Qt.alpha(island.fg, 0.06))
    border.width: 1
    border.color: active
      ? Qt.alpha(tone, 0.65)
      : Qt.alpha(island.fg, chipMa.containsMouse ? 0.18 : 0.08)

    Behavior on color { ColorAnimation { duration: Style.duration(120) } }

    Text {
      id: chipText
      anchors.centerIn: parent
      text: chip.label
      textFormat: Text.PlainText
      renderType: Text.NativeRendering
      font.family: island ? island.fontFamily : "sans-serif"
      font.pixelSize: island ? island.f(10.5) : 10.5
      font.weight: chip.active ? Font.DemiBold : Font.Normal
      color: chip.active ? chip.tone : (island ? island.fgDim : "#cccccc")
    }

    MouseArea {
      id: chipMa
      anchors.fill: parent
      hoverEnabled: true
      cursorShape: Qt.PointingHandCursor
      onClicked: chip.clicked()
    }
  }
}
