pragma ComponentBehavior: Bound
import QtQuick

SliderRow {
    required property SettingsPage page
    required property var input

    title: "Delay until repeat"
    from: 150
    to: 1000
    step: 10
    position: input.repeat_delay ?? KeyboardWords.usualRepeatDelay
    value: `${snappedValue} ms`
    settle: (value, done) => page.run("input.set", { repeat_delay: Math.round(value) }, done)
}
