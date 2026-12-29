pragma ComponentBehavior: Bound
import QtQuick
import Mars.Kit

Column {
    id: remote

    required property var control
    required property Extension ext
    readonly property var notice: control.notice ?? null
    readonly property var folders: control.folders ?? []

    width: parent ? parent.width : implicitWidth
    spacing: Kit.tokens.gap

    Look { id: look }

    Group {
        width: parent.width
        visible: remote.notice !== null
        SettingsRow {
            objectName: "claude.remote.notice"
            size: "tall"
            title: remote.notice?.title ?? ""
            sub: remote.notice?.sub ?? ""
            trail: Component {
                PillButton {
                    objectName: "claude.remote.notice.act"
                    text: remote.notice?.button ?? ""
                    onClicked: remote.ext.call(remote.notice.call, {})
                }
            }
        }
    }
    RowNote {
        x: Kit.tokens.pad
        width: parent.width - 2 * Kit.tokens.pad
        text: "Start Claude here from the Claude app or claude.ai/code, while this computer is awake and online."
    }
    ScrollBox {
        width: parent.width
        maxHeight: look.remoteFoldersMax
        visible: remote.folders.length > 0
        Group {
            width: parent.width
            Repeater {
                model: remote.folders
                SettingsRow {
                    id: row
                    required property var modelData
                    objectName: "claude.remote." + modelData.title
                    size: "tall"
                    indent: true
                    lead: Kit.tokens.glyphFolder
                    title: modelData.title
                    tip: modelData.tip
                    sub: modelData.sub
                    subTone: modelData.tone
                    subDot: modelData.ready ? "on" : ""
                    trail: modelData.switches ? power : modelData.trusts ? trust : null
                    Component {
                        id: power
                        Switch {
                            objectName: row.objectName + ".switch"
                            checked: row.modelData.on
                            act: (on, done) => remote.ext.call("remote_switch", { folder: row.modelData.folder, on: on }, (ok, r) => done(ok, r))
                        }
                    }
                    Component {
                        id: trust
                        PillButton {
                            objectName: row.objectName + ".trust"
                            text: "Trust…"
                            tip: "Claude asks you in a terminal"
                            onClicked: remote.ext.call("remote_trust", { folder: row.modelData.folder })
                        }
                    }
                }
            }
        }
    }
    RowNote {
        x: Kit.tokens.pad
        width: parent.width - 2 * Kit.tokens.pad
        text: "Turns on when you use Claude in a folder, and off after 14 unused days. Folders you turn on stay on."
    }
}
