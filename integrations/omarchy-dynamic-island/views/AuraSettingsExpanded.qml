import QtQuick
import qs.Commons

// Dedicated "Aura" tab inside omarchy-dynamic-island's ExpandedDock.
// Holds all Aura configuration controls (model, TTS, Hey Aura wake-word,
// response bubble/inline switch, new thread) AND the zero-AI Apps & Linux panel,
// keeping the active Siri notch 100% pure and uncluttered when summoned.
Item {
  id: view

  property var island: null
  readonly property var aura: island ? island.aura : null
  readonly property bool belowMode: !island || island.auraResponseMode === "below"
  property string quickTab: "apps" // "apps" | "linux"

  MouseArea {
    anchors.fill: parent
    acceptedButtons: Qt.LeftButton | Qt.RightButton | Qt.MiddleButton
    onClicked: {}
  }

  Column {
    anchors.fill: parent
    anchors.leftMargin: island.s(16)
    anchors.rightMargin: island.s(16)
    anchors.topMargin: island.s(14)
    anchors.bottomMargin: island.s(8)
    spacing: island.s(10)

    // ================================================================
    // HEADER: Mini Siri Orb + Title + Quick Launch Voice / Text
    // ================================================================
    Item {
      width: parent.width
      height: island.s(28)

      Row {
        anchors.left: parent.left
        anchors.verticalCenter: parent.verticalCenter
        spacing: island.s(8)

        SiriOrb {
          width: island.s(24)
          height: island.s(24)
          anchors.verticalCenter: parent.verticalCenter
          audioLevel: 0.12
          mode: "thinking"
          isLocal: false
          animated: view.visible
        }

        Text {
          anchors.verticalCenter: parent.verticalCenter
          text: "Aura"
          textFormat: Text.PlainText
          renderType: Text.NativeRendering
          font.family: island.textFamily
          font.pixelSize: island.f(14)
          font.weight: Font.DemiBold
          color: island.fg
        }

        Text {
          anchors.verticalCenter: parent.verticalCenter
          text: "· Siri AI & Commandes locales"
          textFormat: Text.PlainText
          renderType: Text.NativeRendering
          font.family: island.textFamily
          font.pixelSize: island.f(11)
          color: island.fgDim
        }
      }

      Row {
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        spacing: island.s(6)

        TabChip {
          island: view.island
          label: "󰍬 Parler"
          active: true
          tone: "#38D9FF"
          onClicked: {
            island.collapse()
            if (aura) aura.toggleVoice()
          }
        }

        TabChip {
          island: view.island
          label: "󰌌 Écrire"
          active: false
          tone: island.accentColor
          onClicked: {
            island.collapse()
            if (aura) aura.toggleText()
          }
        }
      }
    }

    // ================================================================
    // CONFIGURATION ROW + RESPONSE MODE SWITCH ("Bulle" ⇄ "Notch")
    // ================================================================
    Rectangle {
      width: parent.width
      height: island.s(62)
      radius: island.s(14)
      color: Qt.alpha(island.fg, 0.04)
      border.width: 1
      border.color: Qt.alpha(island.fg, 0.08)

      Column {
        anchors.fill: parent
        anchors.margins: island.s(8)
        spacing: island.s(6)

        // Top row: Model, TTS, Wake-word, New Chat, Unmute
        Row {
          spacing: island.s(6)

          TabChip {
            island: view.island
            label: "✦ " + (aura ? aura.modelLabel : "H4 · Low")
            active: false
            tone: island.accentColor
            onClicked: if (aura) aura.cycleModel()
          }

          TabChip {
            island: view.island
            label: aura && aura.ttsEnabled ? "󰕾 Voix ON" : "󰝟 Voix OFF"
            active: aura ? aura.ttsEnabled : true
            tone: island.accentColor
            onClicked: if (aura) aura.toggleTts()
          }

          TabChip {
            island: view.island
            label: aura && aura.wakeWordEnabled ? "󰍬 Hey Aura" : "󰍭 Hey OFF"
            active: aura ? aura.wakeWordEnabled : true
            tone: "#38D9FF"
            onClicked: if (aura) aura.toggleWakeWord()
          }

          TabChip {
            island: view.island
            label: "↺ Fil"
            active: false
            tone: island.fgDim
            onClicked: if (aura) aura.newChat()
          }

          TabChip {
            visible: aura && aura.muteWarning.length > 0
            island: view.island
            label: "󰝟 Muet"
            active: true
            tone: island.orangeColor
            onClicked: if (aura) aura.unmute()
          }
        }

        // Bottom row: Response display switch (Bulle dessous vs Dans le notch)
        Item {
          width: parent.width
          height: island.s(22)

          Text {
            anchors.left: parent.left
            anchors.verticalCenter: parent.verticalCenter
            text: "Affichage des réponses"
            textFormat: Text.PlainText
            renderType: Text.NativeRendering
            font.family: island.textFamily
            font.pixelSize: island.f(11)
            color: island.fgDim
          }

          Rectangle {
            id: modeSwitch
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            height: island.s(22)
            width: swRow.implicitWidth + island.s(4)
            radius: height / 2
            color: Qt.alpha(island.fg, 0.06)
            border.width: 1
            border.color: Qt.alpha(island.fg, 0.12)

            Rectangle {
              y: island.s(2)
              height: parent.height - island.s(4)
              radius: height / 2
              x: view.belowMode ? island.s(2) : (belowOpt.width + island.s(2))
              width: view.belowMode ? belowOpt.width : insideOpt.width
              color: Qt.alpha(island.accentColor, 0.28)
              border.width: 1
              border.color: Qt.alpha(island.accentColor, 0.7)
              Behavior on x { NumberAnimation { duration: Style.duration(180); easing.type: Easing.OutCubic } }
              Behavior on width { NumberAnimation { duration: Style.duration(180); easing.type: Easing.OutCubic } }
            }

            Row {
              id: swRow
              anchors.centerIn: parent

              Item {
                id: belowOpt
                height: modeSwitch.height - island.s(4)
                width: belowLbl.implicitWidth + island.s(14)
                Text {
                  id: belowLbl
                  anchors.centerIn: parent
                  text: "󰔀 Bulle dessous"
                  textFormat: Text.PlainText
                  renderType: Text.NativeRendering
                  font.family: island.textFamily
                  font.pixelSize: island.f(10)
                  font.weight: view.belowMode ? Font.DemiBold : Font.Normal
                  color: view.belowMode ? island.fg : island.fgDim
                }
                MouseArea {
                  anchors.fill: parent
                  cursorShape: Qt.PointingHandCursor
                  onClicked: island.setAuraResponseMode("below")
                }
              }

              Item {
                id: insideOpt
                height: modeSwitch.height - island.s(4)
                width: insideLbl.implicitWidth + island.s(14)
                Text {
                  id: insideLbl
                  anchors.centerIn: parent
                  text: "󰍉 Dans le notch"
                  textFormat: Text.PlainText
                  renderType: Text.NativeRendering
                  font.family: island.textFamily
                  font.pixelSize: island.f(10)
                  font.weight: !view.belowMode ? Font.DemiBold : Font.Normal
                  color: !view.belowMode ? island.fg : island.fgDim
                }
                MouseArea {
                  anchors.fill: parent
                  cursorShape: Qt.PointingHandCursor
                  onClicked: island.setAuraResponseMode("inside")
                }
              }
            }
          }
        }
      }
    }

    // ================================================================
    // ZERO-AI QUICK COMMANDS PANEL (Apps + Linux & Système)
    // ================================================================
    Rectangle {
      width: parent.width
      height: island.s(108)
      radius: island.s(14)
      color: Qt.alpha(island.fg, 0.04)
      border.width: 1
      border.color: Qt.alpha(island.fg, 0.08)

      Column {
        anchors.fill: parent
        anchors.margins: island.s(8)
        spacing: island.s(7)

        Item {
          width: parent.width
          height: island.s(22)

          Row {
            anchors.left: parent.left
            anchors.verticalCenter: parent.verticalCenter
            spacing: island.s(5)

            TabChip {
              island: view.island
              label: "󰀻 Apps"
              active: view.quickTab === "apps"
              tone: island.greenColor
              onClicked: view.quickTab = "apps"
            }

            TabChip {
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
            text: "⚡ Exécution locale · sans IA"
            textFormat: Text.PlainText
            renderType: Text.NativeRendering
            font.family: island.textFamily
            font.pixelSize: island.f(9.5)
            color: island.greenColor
          }
        }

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

            TabChip {
              required property var modelData
              island: view.island
              label: modelData.label
              active: false
              tone: island.greenColor
              onClicked: {
                island.collapse()
                if (aura) aura.triggerLocal(modelData.key)
              }
            }
          }
        }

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

            TabChip {
              required property var modelData
              island: view.island
              label: modelData.label
              active: false
              tone: island.accentColor
              onClicked: {
                island.collapse()
                if (aura) aura.triggerLocal(modelData.key)
              }
            }
          }
        }
      }
    }
  }

  component TabChip: Rectangle {
    id: chip
    property var island: null
    property string label: ""
    property bool active: false
    property color tone: island ? island.accentColor : "#4B9EFF"
    signal clicked()

    height: island ? island.s(22) : 22
    width: lbl.implicitWidth + (island ? island.s(12) : 12)
    radius: height / 2
    color: active
      ? Qt.alpha(tone, 0.22)
      : (ma.containsMouse ? Qt.alpha(island.fg, 0.12) : Qt.alpha(island.fg, 0.06))
    border.width: 1
    border.color: active
      ? Qt.alpha(tone, 0.62)
      : Qt.alpha(island.fg, ma.containsMouse ? 0.18 : 0.08)

    Behavior on color { ColorAnimation { duration: Style.duration(120) } }

    Text {
      id: lbl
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
      id: ma
      anchors.fill: parent
      hoverEnabled: true
      cursorShape: Qt.PointingHandCursor
      onClicked: chip.clicked()
    }
  }
}
