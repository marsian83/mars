pragma ComponentBehavior: Bound
import QtQuick

SettingsGroup {
    id: group

    required property var night
    required property Menu menu
    required property var act

    readonly property bool running: !!night.running
    readonly property bool custom: night.schedule === "custom"
    readonly property bool sunset: night.schedule === "sunset"
    readonly property bool placeKnown: !!night.place_known || !running
    readonly property bool knowsWarmth: night.warmth_min !== undefined
    readonly property int warmest: night.warmth_min ?? 0
    readonly property int coolest: night.warmth_max ?? 0
    readonly property int warmthStep: 100
    readonly property string zoneCity: regionTopic.data.time_zone_city ?? regionTopic.data.time_zone ?? ""
    readonly property HeldPick schedulePick: HeldPick { inEffect: group.night.schedule }
    readonly property HeldPick fromPick: HeldPick { inEffect: group.night.from }
    readonly property HeldPick toPick: HeldPick { inEffect: group.night.to }

    Topic { id: regionTopic; name: "region" }

    function set(change: var, done: var): void {
        act("display.nightlight_set", change, done)
    }
    function timeAt(epoch: var): string {
        return epoch ? Format.timeOfDay(new Date(epoch * 1000)) : ""
    }
    function sunTimes(): string {
        if (!night.sunset || !night.sunrise)
            return `No sunset or sunrise today where your time zone is (${zoneCity})`
        return `Sunset ${timeAt(night.sunset)}, sunrise ${timeAt(night.sunrise)} today, from your time zone (${zoneCity})`
    }
    function schedules(): var {
        const offered = [["Off", "off"], ["Custom", "custom"]]
        if (placeKnown || sunset)
            offered.splice(1, 0, ["Sunset to Sunrise", "sunset"])
        return offered
    }

    SettingsRow {
        title: "Night Light"
        sub: group.running ? group.night.stated ?? "" : "Night light isn't running. Turn it on in Activity"
        enabled: group.running
        trail: Component {
            Switch {
                checked: !!group.night.on
                act: (on, done) => group.act("display.nightlight", { on: on }, done)
            }
        }
    }
    SettingsRow {
        title: "Schedule"
        sub: !group.placeKnown ? "Sunset to Sunrise needs a time zone with a location"
           : group.sunset ? group.sunTimes() : ""
        pickMenu: group.menu
        pickOptions: group.schedules()
        pickChosen: group.schedulePick.shown
        onPickMade: schedule => group.schedulePick.choose(schedule, (picked, done) => group.set({ schedule: picked }, done))
    }
    SettingsRow {
        title: "Time zone"
        visible: !group.placeKnown
        value: group.zoneCity
        chevron: true
        clickable: true
        onClicked: group.act("settings.open", { page: "region", row: "Time zone" }, null)
    }
    SettingsRow {
        title: "From"
        visible: group.custom
        pickMenu: group.menu
        pickOptions: Format.halfHours(group.fromPick.shown ?? "", group.toPick.shown ?? "")
        pickChosen: group.fromPick.shown
        onPickMade: time => group.fromPick.choose(time, (picked, done) => group.set({ from: picked }, done))
    }
    SettingsRow {
        title: "To"
        visible: group.custom
        pickMenu: group.menu
        pickOptions: Format.halfHours(group.toPick.shown ?? "", group.fromPick.shown ?? "")
        pickChosen: group.toPick.shown
        onPickMade: time => group.toPick.choose(time, (picked, done) => group.set({ to: picked }, done))
    }
    SliderRow {
        id: warmthRow
        title: "Warmth"
        sub: "Warmer to the right"
        visible: group.knowsWarmth
        enabled: group.running
        from: -group.coolest
        to: -group.warmest
        step: group.warmthStep
        position: -(group.night.warmth ?? group.warmest)
        value: `${-warmthRow.snappedValue} K`
        preview: at => Core.send("display.nightlight_preview", { warmth: -at })
        settle: (at, done) => group.set({ warmth: -at }, done)
    }
}
