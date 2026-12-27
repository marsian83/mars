pragma ComponentBehavior: Bound
import QtQuick

UnfoldingRow {
    id: row

    required property SettingsPage page
    required property var chosen
    required property var act
    readonly property var output: audioTopic.data.sink ?? null
    readonly property bool seeksOthers: OnScreen.shown && expanded && chosen.same_sound === true
    property var devices: ({})
    readonly property var tuning: devices[output?.name] ?? null
    readonly property real balance: tuning?.balance ?? 0
    readonly property var playsElsewhere: streamsTopic.list.find(stream => stream.running && stream.target && stream.target !== output?.name && sinksTopic.list.some(sink => sink.name === stream.target)) ?? null

    key: "listening"
    title: "Easier listening"
    holds: ["Same sound in both ears", "Balance"]
    changed: [chosen.same_sound === true ? "same sound in both ears" : "", balance === 0 ? "" : `balance ${BalanceWords.said(balance)}`]

    Topic { id: audioTopic; name: "audio" }
    Topic {
        id: effectsTopic
        name: row.OnScreen.shown ? "audio.effects" : ""
        onChanged: if (effectsTopic.data.devices !== undefined) row.devices = effectsTopic.data.devices
    }
    Topic { id: streamsTopic; name: row.seeksOthers ? "audio.streams" : "" }
    Topic { id: sinksTopic; name: row.seeksOthers ? "audio.sinks" : "" }

    detail: Component {
        Column {
            SwitchRow {
                nested: true
                title: "Same sound in both ears"
                sub: row.playsElsewhere ? `Not for ${row.playsElsewhere.label}, which plays on another output` : "For one earbud, or hearing with one ear"
                key: "same_sound"
                values: row.chosen
                act: row.act
            }
            BalanceRow {
                nested: true
                title: "Balance"
                sub: `For ${row.output.label}`
                visible: row.tuning !== null
                balance: row.balance
                onMoved: balance => Core.send("audio.effects.output", { device: row.output.name, balance: balance })
            }
        }
    }
}
