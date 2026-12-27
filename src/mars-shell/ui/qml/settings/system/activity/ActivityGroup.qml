pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: group

    required property string groupId
    required property string name
    required property ActivityView page
    readonly property var rows: page.order.shownOf(groupId)
    readonly property list<string> keys: page.order.keysOf(groupId)
    property bool open: true
    readonly property bool unfolded: open || page.order.filtering

    visible: rows.length > 0
    onKeysChanged: order.follow(keys)
    Component.onCompleted: order.follow(keys)

    KeyOrder { id: order }

    FoldHeader {
        width: group.width
        text: group.name
        trail: group.page.totalsOf(group.rows)
        open: group.unfolded
        onToggled: group.open = !group.open
    }
    Grow {
        width: group.width
        open: group.unfolded
        feel: Feels.fit
        SettingsGroup {
            width: group.width
            Repeater {
                model: order
                ActivityRow {
                    groupId: group.groupId
                    page: group.page
                }
            }
        }
    }
}
