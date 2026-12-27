pragma ComponentBehavior: Bound
import QtQuick

SliderRow {
    id: row

    required property SettingsPage page
    required property var textSize
    readonly property var steps: textSize?.steps ?? []

    function stepAt(factor: real): int {
        const at = steps.findIndex(step => step.factor === factor)
        return at < 0 ? steps.findIndex(step => step.factor === 1) : at
    }

    title: "Text size"
    valueNum: false
    from: 0
    to: Math.max(1, steps.length - 1)
    step: 1
    marks: steps.map((_, index) => [index, ""])
    position: stepAt(textSize?.factor ?? 1)
    value: steps[snappedValue]?.name ?? ""
    preview: at => Core.send("fonts.size.preview", { factor: row.steps[at].factor })
    settle: (at, done) => page.run("fonts.size", { factor: row.steps[at].factor }, done)
}
