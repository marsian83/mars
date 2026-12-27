pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    id: choices

    required property var list
    required property var act
    property var held: ({})
    readonly property var levels: [["Show", "show"], ["Quiet", "quiet"], ["Off", "off"]]
    readonly property int hour: 3600

    onListChanged: held = Object.assign({}, ...Object.entries(held)
        .filter(([key, asked]) => !asked.confirmed && !choices.landed(key, asked.level))
        .map(([key, asked]) => ({ [key]: asked })))

    function landed(key: string, level: string): bool {
        return list.some(sender => sender.id === key && sender.level === level)
    }
    function levelOf(sender: var): string {
        return held[sender.id]?.level ?? sender.level ?? "show"
    }
    function levelName(sender: var): string {
        const shown = levelOf(sender)
        return levels.find(([_, level]) => level === shown)?.[0] ?? ""
    }
    function untilWords(sender: var): string {
        return levelOf(sender) !== "show" && sender.until ? Format.until(sender.until) : ""
    }
    function hold(key: string, asked: var): void {
        const others = Object.assign({}, held)
        delete others[key]
        held = asked ? Object.assign(others, { [key]: asked }) : others
    }
    function change(key: string, what: var): void {
        const asked = { level: what.level, confirmed: false }
        if (what.level)
            hold(key, asked)
        act(Object.assign({ key: key }, what), ok => {
            if (choices.held[key] === asked)
                choices.hold(key, ok && !choices.landed(key, asked.level) ? { level: asked.level, confirmed: true } : null)
        })
    }
    function flag(sender: var, name: string, field: string): var {
        const key = sender.id
        let on = !!sender[field]
        return [name, () => {
            on = !on
            choices.change(key, { [field]: on })
        }, on ? "checked" : "unchecked"]
    }
    function levelRows(sender: var): var {
        const key = sender.id
        const shown = levelOf(sender)
        const until = untilWords(sender)
        return levels.map(([name, level]) => [until !== "" && level === shown ? ["", name, `until ${until}`] : name, () => {
            if (level !== shown || until !== "")
                choices.change(key, { level: level })
        }].concat(level === shown ? ["current"] : []))
    }
    function menuFor(sender: var): var {
        const key = sender.id
        const quietFor = hours => () => choices.change(key, { level: "quiet", for_s: hours * choices.hour })
        const timed = [null, ["Quiet for", null, "heading"], ["1 Hour", quietFor(1)], ["8 Hours", quietFor(8)]]
        const whileShown = [null, flag(sender, "Play a Sound", "sound"), flag(sender, "Stay Until Closed", "stays"),
                            flag(sender, "Show During Do Not Disturb", "in_quiet")]
        return levelRows(sender).concat(timed, levelOf(sender) === "show" ? whileShown : [])
    }
}
