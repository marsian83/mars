pragma ComponentBehavior: Bound
import QtQuick

InstallStep {
    id: page

    readonly property var all: Catalog.zones
    readonly property var here: all.find(entry => entry.id === flow.zone) ?? null
    readonly property var suggested: {
        const first = [flow.detectedZone, flow.language.zone].filter(id => id !== "")
        const anchor = all.find(entry => entry.id === first[0]) ?? null
        const offset = anchor?.offset ?? ""
        const picks = []
        for (const id of first) {
            const entry = all.find(candidate => candidate.id === id)
            if (entry && !picks.includes(entry))
                picks.push(entry)
        }
        for (const entry of all) {
            if (picks.length >= Tokens.installerPickShown)
                break
            if (anchor && entry.country === anchor.country && entry.country !== "" && !picks.includes(entry))
                picks.push(entry)
        }
        for (const entry of all) {
            if (picks.length >= Tokens.installerPickShown)
                break
            if (offset !== "" && !picks.includes(entry) && entry.offset === offset)
                picks.push(entry)
        }
        const chosen = all.find(entry => entry.id === flow.zone)
        if (chosen && !picks.includes(chosen))
            picks.splice(Tokens.installerPickShown - 1, picks.length, chosen)
        return picks
    }
    property string problem: ""

    function placeOf(entry: var): string {
        return entry.country !== "" ? `${entry.city}, ${entry.country}` : entry.city
    }
    function squeezed(text: string): string {
        return text.toLowerCase().replace(/\s/g, "").replace(/−/g, "-")
    }

    title: InstallerWords.zone.title
    line: here ? InstallerWords.zone.line(Zones.timeIn(here.id, Clock.minute), Zones.dayIn(here.id, Clock.minute), here.city) : ""
    nextEnabled: !!here
    first: search
    onProceeded: {
        busy = true
        problem = ""
        flow.answer("timezone", { zone: flow.zone }, (ok, reply) => {
            page.busy = false
            if (!ok) {
                page.problem = InstallerCodeWords.replyWords(reply)
                return
            }
            page.flow.forward()
        })
    }

    Column {
        width: page.bodyWidth
        spacing: Tokens.gap

        InstallSearchPick {
            id: search
            width: parent.width
            entries: page.all
            suggested: page.suggested
            chosen: page.flow.zone
            placeholder: InstallerWords.zone.search
            noun: InstallerWords.zone.noun
            name: InstallerWords.zone.list
            titleOf: entry => page.placeOf(entry)
            captionOf: entry => InstallerWords.zone.caption(Zones.timeIn(entry.id, Clock.minute), Zones.offsetOf(entry.id, Clock.minute))
            matches: (entry, query) => entry.city.toLowerCase().includes(query) || entry.country.toLowerCase().includes(query)
                                       || entry.id.toLowerCase().includes(query)
                                       || (query.startsWith("utc") && page.squeezed(entry.offset).startsWith(page.squeezed(query)))
            onChose: entry => {
                page.flow.zone = entry.id
                page.problem = ""
            }
            onEntered: page.proceed()
        }
        Txt {
            width: parent.width
            visible: page.problem !== ""
            role: "danger"
            wrapMode: Text.Wrap
            text: page.problem
        }
    }
}
