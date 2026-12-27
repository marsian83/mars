pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: times

    required property SettingsPage page
    required property var notify
    required property var senders
    required property Menu menu
    readonly property bool dnd: !!notify.dnd
    readonly property real dndUntil: notify.dnd_until ?? 0
    readonly property string untilTime: dndUntil > 0 ? Format.until(dndUntil) : ""
    readonly property string morningTime: Format.wallTime("08:00")
    readonly property int hour: 3600
    readonly property var lengths: ({ hour: { for_s: hour }, morning: { until: "morning" }, always: {} })
    readonly property string length: dndUntil === 0 ? "always" : notify.dnd_for === hour ? "hour" : notify.dnd_for ?? ""
    readonly property list<string> passing: senders.filter(sender => sender.in_quiet && sender.level === "show").map(sender => sender.name)

    function setDnd(on: bool, length: string, done: var): void {
        page.run("notify.dnd", Object.assign({ on: on, from: "settings" }, on ? lengths[length] : {}), done)
    }

    width: parent ? parent.width : implicitWidth

    Topic { id: gameTopic; name: "gamemode" }
    Topic { id: arrangementTopic; name: "arrangement" }

    component WhileRow: SwitchRow { focusable: true }

    Header { text: "Quiet times" }
    SettingsGroup {
        SettingsRow {
            objectName: "notifications.dnd"
            title: "Do Not Disturb"
            sub: !times.dnd ? "" : `${times.untilTime !== "" ? `Until ${times.untilTime}` : "Until you turn it off"}. No pop-ups or sounds.`
            trail: Component {
                Switch {
                    activeFocusOnTab: true
                    Accessible.name: "Do Not Disturb"
                    checked: times.dnd
                    act: (on, done) => times.setDnd(on, "morning", done)
                }
            }
        }
        SegmentedRow {
            objectName: "notifications.length"
            visible: times.dnd
            title: "For how long"
            choices: [{ key: "hour", name: "1 Hour" }, { key: "morning", name: `Until ${times.morningTime}` }, { key: "always", name: "Until I Turn It Off" }]
            chosen: times.length
            act: (length, done) => times.setDnd(true, length, done)
        }
        NightRow {
            night: times.notify.night ?? ({})
            menu: times.menu
            act: (change, done) => times.page.run("notify.choose", change, done)
        }
        WhileRow {
            objectName: "notifications.game"
            title: "While you play a game"
            key: "hold_notifications"
            values: gameTopic.data.choices ?? ({})
            act: (change, done) => times.page.run("gamemode.set", change, done)
        }
        WhileRow {
            objectName: "notifications.sharing"
            title: "While you share your screen"
            key: "while_sharing"
            values: times.notify
            act: (change, done) => times.page.run("notify.choose", change, done)
        }
        WhileRow {
            objectName: "notifications.mirroring"
            title: "While you mirror your screen"
            key: "quiet_while_mirroring"
            values: arrangementTopic.data.choices ?? ({})
            act: (change, done) => times.page.run("arrangement.choose", change, done)
        }
    }
    Gap { wide: false }
    RowNote {
        x: Tokens.pad
        width: times.width - 2 * Tokens.pad
        text: "Timers, alarms and low battery warnings always show."
            + (times.passing.length > 0 ? ` So ${times.passing.length > 1 ? "do" : "does"} ${Format.names(times.passing, times.passing.length)}.` : "")
    }
}
