import QtQuick
import Quickshell
import Quickshell.Io

// Live bridge to the Aura voice/text assistant daemon via $XDG_RUNTIME_DIR/aura-ui-state.json.
// Exposes reactive dictation/response state and dispatches ultra-fast (<1ms) CLI IPC actions.
Scope {
  id: root

  readonly property string statePath: {
    var rt = Quickshell.env("XDG_RUNTIME_DIR") || "/tmp"
    return rt + "/aura-ui-state.json"
  }

  property bool visible: false
  property bool voiceMode: false
  property string mode: "listening" // listening | thinking | tool | speaking
  property bool isLocal: false
  property string statusText: ""
  property real audioLevel: 0.0
  property string cwd: "~"
  property string modelLabel: "H4 · Low"
  property bool ttsEnabled: true
  property bool wakeWordEnabled: true
  property string muteWarning: ""
  property string partialTranscript: ""
  property string transcript: ""
  property bool toolActive: false
  property string toolBadge: ""
  property string responseText: ""
  property string errorText: ""
  property double updatedMs: 0

  readonly property bool hasResponse: responseText.length > 0 || errorText.length > 0 || toolActive
  readonly property bool hasContent: hasResponse || transcript.length > 0
  readonly property string activeDictationText: partialTranscript.length > 0 ? partialTranscript : transcript

  function applyRaw(raw) {
    var txt = String(raw || "").trim()
    if (!txt) return
    var d
    try { d = JSON.parse(txt) } catch (e) { return }
    if (!d || typeof d !== "object") return

    visible = d.visible === true
    voiceMode = d.voice_mode === true
    mode = String(d.mode || "listening")
    isLocal = d.is_local === true
    statusText = String(d.status_text || "")
    audioLevel = Math.max(0, Math.min(1, Number(d.audio_level) || 0))
    cwd = String(d.cwd || "~")
    modelLabel = String(d.model_label || "H4 · Low")
    ttsEnabled = d.tts_enabled !== false
    wakeWordEnabled = d.wake_word_enabled !== false
    muteWarning = String(d.mute_warning || "")
    partialTranscript = String(d.partial_transcript || "")
    transcript = String(d.transcript || "")
    toolActive = d.tool_active === true
    toolBadge = String(d.tool_badge || "")
    responseText = String(d.response_text || "")
    errorText = String(d.error_text || "")
    updatedMs = Number(d.updated_ms) || 0
  }

  FileView {
    id: stateFile
    path: root.statePath
    watchChanges: true
    onFileChanged: reload()
    onLoaded: root.applyRaw(text())
  }

  // Lightweight fallback refresh while Aura is visible so tmpfs atomic renames
  // never miss rapid audio-level or token-streaming updates.
  Timer {
    interval: 85
    repeat: true
    running: root.visible
    onTriggered: stateFile.reload()
  }

  // Slow idle check in case the state file is recreated after daemon restart.
  Timer {
    interval: 1200
    repeat: true
    running: !root.visible
    onTriggered: stateFile.reload()
  }

  function execAura(args) {
    Quickshell.execDetached(["aura"].concat(args))
  }

  function submit(text) {
    var t = String(text || "").trim()
    if (!t) return
    execAura(["submit", t])
  }

  function typing() { execAura(["typing"]) }
  function toggleVoice() { execAura(["toggle-voice"]) }
  function toggleText() { execAura(["toggle-text"]) }
  function cancel() { execAura(["cancel"]) }
  function hide() { execAura(["hide"]) }
  function cycleModel() { execAura(["cycle-model"]) }
  function toggleTts() { execAura(["toggle-tts"]) }
  function toggleWakeWord() { execAura(["toggle-wake-word"]) }
  function unmute() { execAura(["unmute"]) }
  function newChat() { execAura(["new-chat"]) }
  function triggerLocal(actionKey) {
    if (!actionKey) return
    execAura(["local", String(actionKey)])
  }
}
