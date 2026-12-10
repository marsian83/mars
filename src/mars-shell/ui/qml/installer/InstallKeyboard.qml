pragma ComponentBehavior: Bound
import QtQuick

InstallStep {
    id: page

    readonly property var all: Catalog.keyboards
    readonly property var suggested: {
        const wanted = [flow.language.keyboard, "us", "us+intl", "gb"]
        const family = all.find(entry => entry.id === flow.language.keyboard)?.layout ?? ""
        const picks = []
        for (const id of wanted) {
            const entry = all.find(candidate => candidate.id === id)
            if (entry && !picks.includes(entry))
                picks.push(entry)
        }
        for (const entry of all) {
            if (picks.length >= Tokens.installerPickShown)
                break
            if (entry.layout === family && !picks.includes(entry))
                picks.push(entry)
        }
        const chosen = all.find(entry => entry.id === flow.keyboardId)
        if (chosen && !picks.includes(chosen))
            picks.splice(Tokens.installerPickShown - 1, picks.length, chosen)
        return picks.slice(0, Tokens.installerPickShown)
    }
    property string problem: ""

    title: InstallerWords.keyboard.title
    line: InstallerWords.keyboard.line
    nextEnabled: !!flow.keyboard
    first: search
    onProceeded: {
        const chosen = flow.keyboard
        busy = true
        problem = ""
        flow.answer("keyboard", { layout: chosen.layout, variant: chosen.variant, keymap: chosen.keymap }, (ok, reply) => {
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
            chosen: page.flow.keyboardId
            placeholder: InstallerWords.keyboard.search
            noun: InstallerWords.keyboard.noun
            name: InstallerWords.keyboard.list
            captionOf: entry => entry.short
            matches: (entry, query) => entry.name.toLowerCase().includes(query) || entry.id.includes(query) || entry.short.toLowerCase() === query
            onChose: entry => {
                page.flow.keyboardId = entry.id
                page.problem = ""
            }
            onEntered: page.proceed()
        }
        Txt {
            width: parent.width
            visible: page.flow.keyboard?.startsAsUs === true
            role: "caption"
            wrapMode: Text.Wrap
            text: InstallerWords.keyboard.startsAsUs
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
