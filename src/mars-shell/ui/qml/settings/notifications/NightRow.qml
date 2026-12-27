pragma ComponentBehavior: Bound
import QtQuick

SettingsRow {
    id: row

    required property var night
    required property Menu menu
    required property var act
    readonly property int besideFrom: Tokens.textSized(600)
    readonly property bool on: !!night.on
    readonly property bool stacked: on && width < besideFrom
    readonly property var dayNames: ({ mon: "Monday", tue: "Tuesday", wed: "Wednesday", thu: "Thursday", fri: "Friday", sat: "Saturday", sun: "Sunday" })
    readonly property var everyDay: Object.keys(dayNames)
    readonly property var presets: [["Every Day", everyDay], ["Weekdays", everyDay.slice(0, 5)], ["Weekends", everyDay.slice(5)]]
    readonly property var days: daysPick.shown ?? everyDay
    readonly property string from: fromPick.shown ?? ""
    readonly property string to: toPick.shown ?? ""
    readonly property HeldPick daysPick: HeldPick {
        inEffect: row.night.days
        matches: (asked, effect) => (asked ?? []).join() === (effect ?? []).join()
    }
    readonly property HeldPick fromPick: HeldPick { inEffect: row.night.from }
    readonly property HeldPick toPick: HeldPick { inEffect: row.night.to }

    function presetOf(days: var): string {
        return presets.find(([_, preset]) => preset.join() === days.join())?.[0] ?? ""
    }
    function choose(pick: HeldPick, value: var, field: string): void {
        pick.choose(value, (asked, done) => row.act({ [field]: asked }, done))
    }
    function flip(day: string): void {
        const flipped = everyDay.filter(other => (other === day) !== days.includes(other))
        if (flipped.length > 0)
            choose(daysPick, flipped, "night_days")
        menu.rearranged(dayChoices())
    }
    function dayChoices(): var {
        const chosen = Array.from(days)
        const preset = presetOf(chosen)
        return presets.map(([name, days]) => [name, () => row.choose(row.daysPick, days, "night_days")].concat(name === preset ? ["current"] : []))
            .concat([null], everyDay.map(day => [dayNames[day], () => row.flip(day), chosen.includes(day) ? "checked" : "unchecked"]))
    }

    objectName: "notifications.night"
    title: "At night"
    trail: Component {
        Row {
            spacing: Tokens.pad
            Loader {
                active: row.on && !row.stacked
                visible: active
                sourceComponent: times
            }
            Switch {
                anchors.verticalCenter: parent.verticalCenter
                activeFocusOnTab: true
                Accessible.name: row.title
                checked: row.on
                act: (on, done) => row.act({ night: on }, done)
            }
        }
    }
    below: stacked ? times : null

    Component {
        id: times
        Row {
            spacing: Tokens.pad
            PickButton {
                objectName: "notifications.night.days"
                name: "Days"
                text: row.presetOf(row.days) || row.days.map(day => row.dayNames[day].slice(0, 3)).join(", ")
                onOpened: offer(row.menu, row.dayChoices())
            }
            PickButton {
                objectName: "notifications.night.from"
                name: "Starts at"
                text: Format.wallTime(row.from)
                onOpened: offer(row.menu, row.menu.picks(Format.halfHours(row.from, row.to), row.from, time => row.choose(row.fromPick, time, "night_from")))
            }
            Txt {
                anchors.verticalCenter: parent.verticalCenter
                color: Theme.alpha(Theme.fg, Tokens.secondaryAlpha)
                text: "to"
            }
            PickButton {
                objectName: "notifications.night.to"
                name: "Ends at"
                text: Format.wallTime(row.to)
                onOpened: offer(row.menu, row.menu.picks(Format.halfHours(row.to, row.from), row.to, time => row.choose(row.toPick, time, "night_to")))
            }
        }
    }
}
