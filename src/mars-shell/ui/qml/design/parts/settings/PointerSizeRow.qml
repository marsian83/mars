pragma ComponentBehavior: Bound
import QtQuick

SliderRow {
    required property SettingsPage page
    required property var pointer
    readonly property int smallest: pointer.sizes?.smallest ?? 0

    visible: pointer.sizes !== undefined
    from: smallest
    to: pointer.sizes?.largest ?? 0
    step: 1
    pageStep: 8
    position: pointer.in_effect?.size ?? smallest
    value: `${snappedValue} px`
    preview: size => Core.send("pointer.preview", { size: size })
    settle: (size, done) => page.run("pointer.try", { size: size }, done)
}
