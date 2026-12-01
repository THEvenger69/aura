#!/usr/bin/env python3
"""
Idempotent installer/patcher that integrates Aura (dictation bar, Apps/Linux quick panel,
inline vs below-island response switch, secondary response island, and PipeWire mic exclusion)
into an existing ~/.config/omarchy/plugins/omarchy-dynamic-island installation.
"""
from __future__ import annotations

import shutil
import sys
import time
from pathlib import Path


def patch_once(path: Path, marker: str, target: str, replacement: str) -> bool:
    text = path.read_text(encoding="utf-8")
    if marker in text:
        return False
    if target not in text:
        print(f"  [warn] Motif introuvable dans {path.name} pour '{marker}' — ignoré.", file=sys.stderr)
        return False
    path.write_text(text.replace(target, replacement, 1), encoding="utf-8")
    return True


def backup_file(path: Path) -> None:
    ts = int(time.time())
    bak = path.with_name(f"{path.name}.bak.{ts}")
    if not bak.exists():
        shutil.copy2(path, bak)


def main() -> int:
    script_dir = Path(__file__).resolve().parent
    island_dir = Path.home() / ".config/omarchy/plugins/omarchy-dynamic-island"

    if not (island_dir / "Island.qml").exists() or not (island_dir / "IslandModel.js").exists():
        print("==> Plugin omarchy-dynamic-island non détecté — Aura utilisera son HUD autonome.")
        return 0

    print(f"==> Intégration d'Aura dans {island_dir}...")

    # 1. Copy Aura QML modules
    (island_dir / "sources").mkdir(parents=True, exist_ok=True)
    (island_dir / "views").mkdir(parents=True, exist_ok=True)
    shutil.copy2(script_dir / "sources/Aura.qml", island_dir / "sources/Aura.qml")
    shutil.copy2(script_dir / "views/SiriOrb.qml", island_dir / "views/SiriOrb.qml")
    shutil.copy2(script_dir / "views/AuraView.qml", island_dir / "views/AuraView.qml")
    shutil.copy2(script_dir / "views/AuraResponseIsland.qml", island_dir / "views/AuraResponseIsland.qml")
    shutil.copy2(script_dir / "views/AuraSettingsExpanded.qml", island_dir / "views/AuraSettingsExpanded.qml")

    # 2. Patch IslandModel.js idempotently
    model_js = island_dir / "IslandModel.js"
    backup_file(model_js)
    patch_once(
        model_js,
        '"aura-bar":',
        '  "permission-more": { w: 404, h: 214, r: 38 }\n}',
        '  "permission-more": { w: 404, h: 214, r: 38 },\n  "aura-bar":      { w: 540, h: 86,  r: 30 }\n}',
    )
    patch_once(
        model_js,
        'if (state.auraActive) return "aura-bar"',
        'function viewFor(state) {\n  if (state.permission && !state.calendarTyping) return state.permissionExpanded ? "permission-more" : "permission"',
        'function viewFor(state) {\n  if (state.permission && !state.calendarTyping && !state.auraActive) return state.permissionExpanded ? "permission-more" : "permission"\n  if (state.auraActive) return "aura-bar"',
    )
    patch_once(
        model_js,
        'function auraSize(info)',
        'function sizeFor(view, counts, notch) {\n  var base\n  if (view === "inbox-expanded") base = inboxSize(counts && counts.inbox || 0)',
        '''function auraSize(info) {
  var h = 86
  if (info && info.quickOpen) h += 104
  if (info && info.inlineResponse) {
    var chars = Number(info.responseLen) || 0
    var lines = Math.max(2, Math.min(8, Math.ceil(chars / 56) + (Number(info.responseLines) || 0)))
    var bodyH = Math.max(48, Math.min(162, lines * 21))
    h += 34 + bodyH
  }
  return { w: 540, h: h, r: h > 110 ? 32 : 30 }
}

function sizeFor(view, counts, notch) {
  var base
  if (view === "aura-bar") base = auraSize(counts && counts.aura)
  else if (view === "inbox-expanded") base = inboxSize(counts && counts.inbox || 0)''',
    )
    patch_once(
        model_js,
        'aura-wake',
        '''function isMicStream(node) {
  if (!node || !node.isStream || node.isSink !== false) return false
  var name = String(node.name || "").toLowerCase()
  return name.indexOf("peak") === -1 && name.indexOf("monitor") === -1 && name.indexOf("cava") === -1
}''',
        '''function isMicStream(node) {
  if (!node || !node.isStream || node.isSink !== false) return false
  var name = String(node.name || "").toLowerCase()
  var desc = String(node.description || "").toLowerCase()
  var nick = String(node.nickname || "").toLowerCase()
  var combined = name + " " + desc + " " + nick
  return name.indexOf("peak") === -1
    && name.indexOf("monitor") === -1
    && name.indexOf("cava") === -1
    && combined.indexOf("aura-wake") === -1
    && combined.indexOf("aura-voice") === -1
    && name !== "aura"
}''',
    )
    patch_once(
        model_js,
        'auraResponseMode:',
        '  phone: true\n}',
        '  phone: true,\n  auraResponseMode: "inside"\n}',
    )

    # 3. Patch Island.qml idempotently
    island_qml = island_dir / "Island.qml"
    backup_file(island_qml)
    patch_once(
        island_qml,
        'Aura { id: auraSource }',
        '  function agentsRespond(id, decision) {\n    return agentSource.respondPermission(id, decision)\n  }',
        '''  function agentsRespond(id, decision) {
    return agentSource.respondPermission(id, decision)
  }

  // ---- Aura voice & text assistant integration
  Aura { id: auraSource }
  readonly property alias aura: auraSource
  readonly property string auraResponseMode: {
    var m = String(setting("auraResponseMode", "inside"))
    return m === "below" ? "below" : "inside"
  }
  property bool auraQuickActionsOpen: false

  function setAuraResponseMode(mode) {
    var next = String(mode) === "below" ? "below" : "inside"
    if (next === auraResponseMode) return
    saveSettings({ auraResponseMode: next })
  }

  function toggleAuraResponseMode() {
    setAuraResponseMode(auraResponseMode === "inside" ? "below" : "inside")
  }''',
    )
    patch_once(
        island_qml,
        'if (v === "aura-bar")',
        '    if (v === "permission" || v === "permission-more") {',
        '''    if (v === "aura-bar") {
      var atone = auraSource.errorText.length > 0 ? urgentColor
        : (auraSource.isLocal ? greenColor
          : (auraSource.mode === "listening" ? "#38D9FF"
            : (auraSource.mode === "tool" ? orangeColor
              : (auraSource.mode === "speaking" ? "#A855F7" : accentColor))))
      return {
        tone: atone,
        level: Math.min(1.0, 0.72 + auraSource.audioLevel * 0.28),
        pulse: auraSource.mode === "listening" || auraSource.mode === "thinking" || auraSource.mode === "tool",
        period: auraSource.mode === "listening" ? 1100 : 1800
      }
    }
    if (v === "permission" || v === "permission-more") {''',
    )
    patch_once(
        island_qml,
        'auraActive: auraSource.visible',
        '  readonly property string view: Model.viewFor({\n    userExpanded: userExpanded,',
        '  readonly property string view: Model.viewFor({\n    auraActive: auraSource.visible,\n    userExpanded: userExpanded,',
    )
    patch_once(
        island_qml,
        'inlineResponse: auraResponseMode === "inside"',
        '  readonly property var viewCounts: ({ inbox: inbox.length, outputs: audioOutputs.length, agents: agentSource.sessions.length })',
        '''  readonly property var viewCounts: ({
    inbox: inbox.length,
    outputs: audioOutputs.length,
    agents: agentSource.sessions.length,
    aura: {
      quickOpen: auraQuickActionsOpen,
      inlineResponse: auraResponseMode === "inside" && auraSource.hasContent,
      responseLen: (auraSource.errorText || auraSource.responseText).length,
      responseLines: (auraSource.errorText || auraSource.responseText).split("\\n").length - 1
    }
  })''',
    )
    patch_once(
        island_qml,
        '&& !auraSource.visible',
        'readonly property bool showBubble: secondary !== "" && !userExpanded && hud === null && agentSource.currentPermission === null',
        'readonly property bool showBubble: secondary !== "" && !userExpanded && hud === null && agentSource.currentPermission === null && !auraSource.visible',
    )
    patch_once(
        island_qml,
        'function auraResponseMode(mode: string): string',
        '    function refreshQuota(): string { agentSource.refreshQuota(true, ""); return "ok" }',
        '''    function refreshQuota(): string { agentSource.refreshQuota(true, ""); return "ok" }
    function auraResponseMode(mode: string): string {
      if (mode === "toggle") { root.toggleAuraResponseMode(); return root.auraResponseMode }
      if (mode === "inside" || mode === "below") { root.setAuraResponseMode(mode); return mode }
      return "usage: auraResponseMode inside|below|toggle"
    }''',
    )
    patch_once(
        island_qml,
        'responseMode: root.auraResponseMode',
        '        agents: agentSource.snapshot(),\n        phone: phoneSource.snapshot(),',
        '''        agents: agentSource.snapshot(),
        aura: {
          visible: root.aura.visible,
          mode: root.aura.mode,
          responseMode: root.auraResponseMode,
          hasContent: root.aura.hasContent
        },
        phone: phoneSource.snapshot(),''',
    )
    patch_once(
        island_qml,
        'root.calendarTyping || root.aura.visible',
        '    WlrLayershell.keyboardFocus: root.calendarTyping ? WlrKeyboardFocus.Exclusive : WlrKeyboardFocus.None',
        '    WlrLayershell.keyboardFocus: (root.calendarTyping || root.aura.visible) ? WlrKeyboardFocus.Exclusive : WlrKeyboardFocus.None',
    )
    patch_once(
        island_qml,
        'if (root.aura.visible) root.aura.cancel()',
        '''    Shortcut {
      sequence: "Escape"
      enabled: root.calendarTyping
      onActivated: root.calendarAdding = false
    }''',
        '''    Shortcut {
      sequence: "Escape"
      enabled: root.calendarTyping || root.aura.visible
      onActivated: {
        if (root.aura.visible) root.aura.cancel()
        else root.calendarAdding = false
      }
    }''',
    )
    patch_once(
        island_qml,
        'Region { item: auraResponseIsland; intersection: Intersection.Combine }',
        '''    mask: Region {
      item: island
      Region { item: bubble; intersection: Intersection.Combine }
    }''',
        '''    mask: Region {
      item: island
      Region { item: bubble; intersection: Intersection.Combine }
      Region { item: auraResponseIsland; intersection: Intersection.Combine }
    }''',
    )
    patch_once(
        island_qml,
        'AuraResponseIsland {',
        '''          ViewSlot {
            active: root.showing("permission-more")
            width: root.s(root.slotSize("permission-more").w); height: root.s(root.slotSize("permission-more").h)
            PermissionView { anchors.fill: parent; island: root }
          }
        }
      }''',
        '''          ViewSlot {
            active: root.showing("permission-more")
            width: root.s(root.slotSize("permission-more").w); height: root.s(root.slotSize("permission-more").h)
            PermissionView { anchors.fill: parent; island: root }
          }

          ViewSlot {
            active: root.showing("aura-bar")
            width: island.width; height: island.height
            AuraView { anchors.fill: parent; island: root }
          }
        }
      }

      AuraResponseIsland {
        id: auraResponseIsland
        island: root
        anchorIsland: island
        z: 5
      }''',
    )

    print("==> Intégration omarchy-dynamic-island terminée avec succès.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
