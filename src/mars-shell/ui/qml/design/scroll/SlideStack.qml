pragma ComponentBehavior: Bound
import QtQuick

Item {
    id: stack
    property Component page
    readonly property var current: _first ? one.item : two.item
    readonly property var other: _first ? two.item : one.item
    property bool _first: true
    property real _t: 1
    property int _dir: 0
    property real _outFrom: 0
    property real _outShown: 1

    clip: _t < 1
    implicitWidth: current ? current.implicitWidth : 0
    implicitHeight: current ? current.implicitHeight : 0

    function show(view: var, dir: int): void {
        const next = other
        if (!next)
            return
        const outgoing = _first ? one : two
        _outFrom = outgoing.x
        _outShown = outgoing.opacity
        next.view = view
        _first = !_first
        _dir = dir
        if (dir === 0 || !visible) {
            slide.stop()
            _t = 1
        } else {
            slide.restart()
        }
    }

    function _x(isCurrent: bool): real {
        if (Tokens.reducedMotion)
            return 0
        return isCurrent ? _dir * width * (1 - _t) : _outFrom + (-_dir * width - _outFrom) * _t
    }

    function _shown(isCurrent: bool): real {
        if (!Tokens.reducedMotion)
            return 1
        return isCurrent ? _t : _outShown * (1 - _t)
    }

    NumberAnimation {
        id: slide
        target: stack
        property: "_t"
        from: 0
        to: 1
        duration: Tokens.slideMs
        easing.type: Easing.OutCubic
    }

    Loader {
        id: one
        width: stack.width
        sourceComponent: stack.page
        visible: stack._first || stack._t < 1
        x: stack._x(stack._first)
        opacity: stack._shown(stack._first)
    }
    Loader {
        id: two
        width: stack.width
        sourceComponent: stack.page
        visible: !stack._first || stack._t < 1
        x: stack._x(!stack._first)
        opacity: stack._shown(!stack._first)
    }
}
