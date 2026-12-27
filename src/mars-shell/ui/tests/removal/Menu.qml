import QtQuick

Item {
    property string heading
    property var whenAnswered: null
    readonly property bool asks: whenAnswered !== null

    function confirmWithAnswer(item: Item, verb: string, words: string, answered: var): void {
        heading = words
        whenAnswered = answered
    }
    function settle(confirmed: bool): void {
        const answered = whenAnswered
        whenAnswered = null
        if (answered)
            answered(confirmed)
    }
    function dismiss(): void {
        settle(false)
    }
}
