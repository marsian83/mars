pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: info

    required property ActivityView page
    readonly property var energy: page.energy
    readonly property var meterNames: ({ package: "the processor's own counter", battery: "the battery" })
    readonly property list<string> meters: (energy.meters ?? []).map(meter => meterNames[meter] ?? meter)
    readonly property var facts: [
        ["Measured now", page.format.watts(energy.total_w)],
        ["Processor and graphics", page.format.watts(energy.package_w)],
        ["Screen, Wi-Fi, disk", page.format.watts(energy.rest_w)],
        ["Idle floor", page.format.watts(energy.idle_w)]
    ].filter(fact => fact[1] !== "")

    width: Tokens.activityInfoWidth
    padding: Tokens.pad
    spacing: Tokens.pad

    Txt {
        width: info.width - 2 * info.padding
        role: "strong"
        text: "How energy is counted"
    }
    Txt {
        width: info.width - 2 * info.padding
        role: "sub"
        wrapMode: Text.Wrap
        text: (info.meters.length === 1 ? `One meter on this computer measures power: ${info.meters[0]}.`
              : `${info.meters.length === 2 ? "Two meters" : "Its meters"} on this computer measure power: ${info.meters.join(" and ")}.`)
              + " Everything else here is shared out from what they measure."
    }
    Column {
        width: info.width - 2 * info.padding
        Repeater {
            model: info.facts.length
            Item {
                id: fact
                required property int index
                width: parent.width
                height: factName.implicitHeight + Tokens.controlGap
                Txt {
                    id: factName
                    anchors.verticalCenter: parent.verticalCenter
                    role: "sub"
                    text: info.facts[fact.index]?.[0] ?? ""
                }
                Txt {
                    anchors.right: parent.right
                    anchors.verticalCenter: parent.verticalCenter
                    num: true
                    text: info.facts[fact.index]?.[1] ?? ""
                }
            }
        }
    }
    Txt {
        width: info.width - 2 * info.padding
        role: "sub"
        wrapMode: Text.Wrap
        text: "The idle floor is what the chip draws with nothing running. It belongs to nobody, so no row carries it."
    }
    Txt {
        width: info.width - 2 * info.padding
        role: "sub"
        wrapMode: Text.Wrap
        text: "The rest is shared between the rows by the processor and graphics time each one used in the last 10 seconds. Rows show a level, Low, Medium or High, because per-row watts are only estimates; the rows and the idle floor always add up to the measured total."
    }
    Txt {
        width: info.width - 2 * info.padding
        visible: info.energy.fit_error_w !== null && info.energy.fit_error_w !== undefined
        role: "accent"
        num: true
        wrapMode: Text.Wrap
        text: `The estimate matches the meter within ${info.page.format.watts(info.energy.fit_error_w)}`
    }
}
