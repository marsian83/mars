pragma ComponentBehavior: Bound
import QtQuick
import Mars.Kit

Column {
    id: page

    required property var usage
    required property Extension ext
    readonly property var limits: usage.limits ?? []

    width: parent ? parent.width : implicitWidth
    spacing: Kit.tokens.gap

    Look { id: look }

    Group {
        width: parent.width
        visible: !!page.usage.signed_out
        SettingsRow {
            size: "tall"
            title: "Signed out of Claude"
            sub: "Sign in to see your usage"
            trail: Component {
                PillButton {
                    objectName: "claude.usage.signin"
                    text: "Sign in"
                    onClicked: page.ext.call("sign_in", {})
                }
            }
        }
    }
    Group {
        width: parent.width
        visible: page.limits.length > 0
        Repeater {
            model: page.limits
            SettingsRow {
                id: limit
                required property var modelData
                title: modelData.name
                value: modelData.used
                valueNum: true
                below: Column {
                    spacing: Kit.tokens.gap
                    LevelBar {
                        width: parent.width
                        value: limit.modelData.share
                        mark: limit.modelData.week_gone ?? -1
                        color: look.levelColour(limit.modelData.level)
                    }
                    RowNote {
                        x: 0
                        width: parent.width
                        text: limit.modelData.resets ?? ""
                    }
                }
            }
        }
    }
    RowNote {
        x: Kit.tokens.pad
        width: parent.width - 2 * Kit.tokens.pad
        visible: text !== ""
        text: page.usage.note ?? ""
    }
}
