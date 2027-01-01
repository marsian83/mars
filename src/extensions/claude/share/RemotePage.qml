pragma ComponentBehavior: Bound
import QtQuick
import Mars.Kit

Column {
    id: remote

    required property var control
    required property Extension ext
    required property var sessions
    required property string missed
    property string opened: ""
    readonly property var notice: control.notice ?? null
    readonly property var folders: control.folders ?? []

    signal sessionPicked(var session)
    signal chatPicked(string folder, var chat)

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
                RemoteFolder {
                    required property var modelData
                    objectName: "claude.remote." + modelData.title
                    place: modelData
                    sessions: remote.sessions
                    ext: remote.ext
                    missed: remote.missed
                    expanded: remote.opened === modelData.folder
                    onClicked: remote.opened = expanded ? "" : modelData.folder
                    onSessionPicked: session => remote.sessionPicked(session)
                    onChatPicked: chat => remote.chatPicked(modelData.folder, chat)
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
