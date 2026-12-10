pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: fact

    required property string text
    property int align: Text.AlignLeft
    property string heading: "Did you know?"

    Txt {
        width: fact.width
        horizontalAlignment: fact.align
        role: "header"
        text: fact.heading
    }
    Txt {
        width: fact.width
        horizontalAlignment: fact.align
        role: "sub"
        wrapMode: Text.Wrap
        text: fact.text
    }
}
