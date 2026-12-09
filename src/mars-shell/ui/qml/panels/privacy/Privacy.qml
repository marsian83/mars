pragma ComponentBehavior: Bound
import QtQuick

Popover {
    id: privacy
    name: "privacy"
    contentReady: captureTopic.ready

    Topic { id: captureTopic; name: privacy.inUse ? "capture" : "" }

    readonly property list<var> apps: captureTopic.data.apps ?? []
    readonly property list<var> recent: captureTopic.data.recent ?? []

    PanelCard {
        id: card
        Column {
            width: card.contentWidth
            spacing: Tokens.groupGap

            Txt {
                visible: privacy.apps.length === 0
                width: parent.width
                role: "empty"
                text: "Nothing is using your screen"
            }
            Group {
                visible: privacy.apps.length > 0
                width: parent.width
                Repeater {
                    model: privacy.apps
                    InUseRow {
                        required property var modelData
                        app: modelData
                    }
                }
            }
            Txt {
                visible: privacy.recent.length > 0
                width: parent.width
                role: "header"
                text: "Recently"
            }
            Group {
                visible: privacy.recent.length > 0
                width: parent.width
                Repeater {
                    model: privacy.recent
                    SettingsRow {
                        required property var modelData
                        title: Format.inUseName(modelData)
                        iconNames: modelData.icon ? [modelData.icon] : null
                        lead: modelData.icon ? "" : Tokens.glyphShareScreen
                        sub: Format.inUseRecently(modelData)
                    }
                }
            }
        }
    }
}
