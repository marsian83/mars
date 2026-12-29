pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: shortcuts

    required property var closeThen
    property var keys: ({})

    readonly property var nightLight: displayTopic.data.nightlight ?? ({})
    readonly property bool nightLightOn: !!nightLight.on
    readonly property bool recording: !!recordTopic.data.on
    readonly property int count: buttons.children.length
    readonly property real spread: (buttons.width - count * Tokens.shortcutButton) / (count - 1)

    function logged(what: string): var { return Core.logged(`notifications: ${what}`) }
    function readKeys(): void {
        Core.call("hypr.bindings", {}, (ok, reply) => {
            if (ok)
                shortcuts.keys = shortcuts.keysById(reply.groups)
        })
    }
    function keysById(groups: var): var {
        const byId = {}
        for (const group of groups)
            for (const binding of group.bindings)
                if (binding.id && binding.combos.length > 0)
                    byId[binding.id] = Array.from(binding.combos[0]).join("+")
        return byId
    }

    component ShortcutButton: GlyphButton {
        width: Tokens.shortcutButton
        height: Tokens.shortcutButton
        filled: true
        glyphSize: Tokens.shortcutGlyph
    }

    Topic { id: displayTopic; name: "display" }
    Topic { id: recordTopic; name: "record" }

    Divider {}

    Row {
        id: buttons
        x: Tokens.gap
        width: shortcuts.width - 2 * Tokens.gap
        spacing: shortcuts.spread

        ShortcutButton {
            objectName: "notifications.shortcut.nightLight"
            glyph: Tokens.glyphNightLight
            on: shortcuts.nightLightOn
            enabled: !!shortcuts.nightLight.running
            tip: !enabled ? "Night light isn't running" : shortcuts.nightLightOn ? "Turn Night Light off" : "Turn Night Light on"
            tipKeys: shortcuts.keys["shell.night-light"] ?? ""
            onClicked: Core.call("display.nightlight", { on: !shortcuts.nightLightOn }, shortcuts.logged("night light"))
        }
        ShortcutButton {
            objectName: "notifications.shortcut.screenshot"
            glyph: Tokens.glyphScreenshot
            tip: "Screenshot"
            tipKeys: shortcuts.keys["capture.region"] ?? ""
            onClicked: shortcuts.closeThen(() => Core.call("capture.screenshot", { area: "region" }, shortcuts.logged("screenshot")))
        }
        ShortcutButton {
            objectName: "notifications.shortcut.record"
            glyph: shortcuts.recording ? Tokens.glyphStop : Tokens.glyphRecord
            swap: GlyphSwap { among: [Tokens.glyphStop, Tokens.glyphRecord] }
            on: shortcuts.recording
            tip: shortcuts.recording ? "Stop recording" : "Record the screen"
            tipKeys: shortcuts.keys["capture.record"] ?? ""
            onClicked: {
                const toggle = () => Core.call("capture.record", {}, shortcuts.logged("record"))
                if (shortcuts.recording)
                    toggle()
                else
                    shortcuts.closeThen(toggle)
            }
        }
        ShortcutButton {
            objectName: "notifications.shortcut.clipboard"
            glyph: Tokens.glyphClipboard
            tip: "Clipboard history"
            tipKeys: shortcuts.keys["shell.clipboard"] ?? ""
            onClicked: shortcuts.closeThen(() => Shell.dispatch("open", "clipboard"))
        }
        ShortcutButton {
            objectName: "notifications.shortcut.settings"
            glyph: Tokens.glyphSettings
            tip: "Settings"
            onClicked: shortcuts.closeThen(() => Launch.call("settings.open", {}, shortcuts.logged("settings")))
        }
    }
}
