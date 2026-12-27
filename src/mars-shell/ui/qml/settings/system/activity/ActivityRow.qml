pragma ComponentBehavior: Bound
import QtQuick

SettingsRow {
    id: entry

    required property string key
    required property int index
    required property string groupId
    required property ActivityView page
    readonly property var sample: page.order.rowsOf(groupId).find(row => row.id === key) ?? ({})
    readonly property bool off: sample.state === "off"
    readonly property list<string> dependents: page.dependentsOn(key)
    readonly property bool offTakesOthers: !off && dependents.length > 0
    readonly property string needsOff: page.offNeedOf(sample)
    readonly property string working: sample.pending ?? ""
    readonly property bool quitting: working === "quitting"
    property bool restarting: false
    readonly property bool restartShown: restarting || working === "restarting"
    property bool restarted: false
    property bool flipTakesOthers: false
    readonly property bool foundInside: page.order.matchesOnlyInside(sample)
    property bool openedToShowFound: false

    visible: page.order.matches(sample)
    title: sample.name ?? ""
    lead: page.format.glyphOf(sample)
    iconNames: (sample.icon ?? "") !== "" ? [sample.icon] : null
    sub: page.format.subOf(sample, needsOff)
    subTone: needsOff !== "" && !off ? "attention" : ""
    faded: off
    fadeTrail: false
    growFeel: Feels.fit
    clickable: true
    onClicked: expanded = !expanded
    transform: Resorted { item: entry; index: entry.index }
    onFoundInsideChanged: {
        if (foundInside && !expanded) {
            expanded = true
            openedToShowFound = true
        } else if (!foundInside && openedToShowFound) {
            expanded = false
            openedToShowFound = false
        }
    }

    function askFlip(on: bool, control: Switch, answered: var): void {
        flipTakesOthers = !on && offTakesOthers
        if (flipTakesOthers)
            page.askOff(sample.name, dependents, control, answered)
        else
            answered(true)
    }
    function restart(): void {
        restarting = true
        restarted = false
        page.run("activity.restart", { id: key }, ok => {
            entry.restarting = false
            entry.restarted = ok
            if (ok)
                justNow.restart()
        })
    }

    Timer {
        id: justNow
        interval: entry.page.justNowMs
        onTriggered: entry.restarted = false
    }

    trail: Component {
        ColumnCells {
            values: entry.page.cellsOf(entry.sample)
            end: entry.sample.switchable ? featureSwitch : null
            busy: entry.working !== "" || entry.restarting
        }
    }
    Component {
        id: featureSwitch
        Switch {
            id: control
            checked: !entry.off
            asks: (on, answered) => entry.askFlip(on, control, answered)
            act: (on, done) => entry.page.setFeature(entry.key, on, entry.flipTakesOthers, done)
        }
    }
    detail: Component {
        ActivityDetail {
            row: entry
        }
    }
}
