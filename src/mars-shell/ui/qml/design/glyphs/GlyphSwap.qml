pragma ComponentBehavior: Bound
import QtQuick

QtObject {
    property list<string> among
    property point feel: Feels.swap
    property bool busy: false
    property Component drawing: null
}
