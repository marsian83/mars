pragma ComponentBehavior: Bound
import QtQuick

Page {
    id: page
    required property Sound panel
    required property SoundNames names
    required property Topic sinks
    required property Topic sources
    required property Topic streams
    required property Topic recordings
    name: "app"
    title: app ? app.title : ""

    readonly property bool recording: panel.appRecording
    readonly property var app: (recording ? recordings : streams).list.find(row => row.node === panel.appNode) ?? null
    readonly property var devices: (recording ? sources : sinks).list
    readonly property var current: panel.audioState[recording ? "source" : "sink"] ?? null
    readonly property var balanceRange: [-1, 1]
    readonly property bool sameSound: !!panel.effectsState.same_sound && !!app && (!app.target || app.target === current?.name)

    function route(to: var): void {
        Core.call("audio.route", to === null ? { node: panel.appNode } : { node: panel.appNode, to: to }, Core.logged("sound: route"))
    }

    ScrollBox {
        width: parent.width
        maxHeight: Math.max(page.panel.mainHeight - Tokens.navHeight, Tokens.tallPageMaxHeight)

        Group {
            width: parent.width
            visible: page.app !== null
            AppLevel {
                objectName: "sound.appPage.level"
                stream: page.app ?? ({ icons: [], glyph: "", title: "", value: "", volume: 0, muted: false })
                openable: false
                onMoved: v => page.panel.setVolume(page.app, v)
            }
        }

        Header { text: page.recording ? "Listens To" : "Plays On" }
        Group {
            width: parent.width
            SettingsRow {
                objectName: "sound.appPage.default"
                title: "Default"
                sub: page.current ? `Follows the ${page.recording ? "input" : "output"}, now ${page.current.label}` : ""
                check: !!page.app && !page.app.target
                clickable: true
                onClicked: page.route(null)
            }
            Repeater {
                model: page.devices.length
                SettingsRow {
                    required property int index
                    readonly property var device: page.devices[index] ?? ({ label: "", glyph: "", name: "" })
                    objectName: "sound.appPage.device." + index
                    title: device.label
                    lead: device.glyph
                    check: !!page.app && page.app.target === device.name
                    clickable: true
                    onClicked: page.route(device.name)
                }
            }
        }

        Header { text: "Sound"; visible: !page.recording }
        Group {
            width: parent.width
            visible: !page.recording
            SoundParamRow {
                objectName: "sound.appPage.balance"
                names: page.names
                label: "Balance"
                unit: "balance"
                range: page.balanceRange
                enabled: !page.sameSound
                current: page.app ? page.app.balance : 0
                onMoved: v => Core.send("audio.balance", { node: page.panel.appNode, balance: v })
            }
        }
        Footer {
            visible: !page.recording && page.sameSound
            text: "Both ears get the same sound, so an app's own balance only makes it quieter."
        }
        EmptyState {
            visible: page.app === null
            text: "This app stopped playing."
        }
    }
}
