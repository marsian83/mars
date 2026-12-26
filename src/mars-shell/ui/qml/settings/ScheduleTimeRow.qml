pragma ComponentBehavior: Bound
import QtQuick

SettingsRow {
    id: row

    required property string otherEnd
    readonly property int halfHours: 48

    function wallTime(text: string): string {
        const [hour, minute] = text.split(":").map(Number)
        return Format.timeOfDay(new Date(2000, 0, 1, hour, minute))
    }

    pickOptions: {
        if (!visible)
            return []
        const offered = Array.from({ length: halfHours }, (_, i) => `${Format.two(Math.floor(i / 2))}:${i % 2 ? "30" : "00"}`)
            .filter(time => time !== otherEnd)
        if (pickChosen && !offered.includes(pickChosen))
            offered.push(pickChosen)
        offered.sort()
        return offered.map(time => [row.wallTime(time), time])
    }
}
