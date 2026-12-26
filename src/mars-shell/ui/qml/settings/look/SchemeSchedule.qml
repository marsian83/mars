pragma ComponentBehavior: Bound
import QtQuick

SettingsGroup {
    id: group

    required property Menu menu
    required property var schemes
    required property var runFor
    required property bool trying
    readonly property var schedule: scheduleTopic.data
    readonly property HeldPick mode: HeldPick { inEffect: group.schedule.mode ?? "off" }
    readonly property HeldPick day: HeldPick { inEffect: group.schedule.day }
    readonly property HeldPick night: HeldPick { inEffect: group.schedule.night }
    readonly property HeldPick morning: HeldPick { inEffect: group.schedule.from }
    readonly property HeldPick evening: HeldPick { inEffect: group.schedule.to }
    readonly property bool automatic: mode.shown !== "off"
    readonly property bool custom: mode.shown === "custom"
    readonly property var choices: automatic ? schemes.map(scheme => [scheme.name, scheme.id]) : []

    Topic { id: scheduleTopic; name: "theme.schedule" }

    function choose(pick: HeldPick, field: string, value: string): void {
        pick.choose(value, (chosen, done) => runFor(`theme.schedule.${field}`, "theme.schedule", { [field]: chosen }, done))
    }
    function summary(): string {
        if (schedule.error)
            return schedule.error
        if (!automatic)
            return "Choose different colour schemes for day and night"
        if (trying)
            return "Automatic changes wait while you try a theme"
        if (mode.shown === "sunset")
            return "Uses the same location as Night Light, even when it’s off"
        if (!schedule.next)
            return ""
        const time = Format.timeOfDay(new Date(schedule.next * 1000))
        return schedule.phase === "day" ? `Night scheme at ${time}` : `Day scheme at ${time}`
    }

    SettingsRow {
        title: "Automatic switching"
        enabled: scheduleTopic.ready
        sub: group.summary()
        subError: !!group.schedule.error
        pickMenu: group.menu
        pickOptions: [["Off", "off"], ["Sunrise to Sunset", "sunset"], ["Custom", "custom"]]
        pickChosen: group.mode.shown
        onPickMade: value => group.choose(group.mode, "mode", value)
    }
    SettingsRow {
        title: "Day scheme"
        visible: group.automatic
        pickMenu: group.menu
        pickOptions: group.choices
        pickChosen: group.day.shown
        onPickMade: value => group.choose(group.day, "day", value)
    }
    ScheduleTimeRow {
        title: "Day starts"
        visible: group.custom
        pickMenu: group.menu
        pickChosen: group.morning.shown
        otherEnd: group.evening.shown ?? ""
        onPickMade: value => group.choose(group.morning, "from", value)
    }
    SettingsRow {
        title: "Night scheme"
        visible: group.automatic
        pickMenu: group.menu
        pickOptions: group.choices
        pickChosen: group.night.shown
        onPickMade: value => group.choose(group.night, "night", value)
    }
    ScheduleTimeRow {
        title: "Night starts"
        visible: group.custom
        pickMenu: group.menu
        pickChosen: group.evening.shown
        otherEnd: group.morning.shown ?? ""
        onPickMade: value => group.choose(group.evening, "to", value)
    }
}
