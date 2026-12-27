import QtQuick

Txt {
    required property string known

    num: true
    color: Theme.alpha(Theme.fg, known === "now" ? Tokens.secondaryAlpha : Tokens.tertiaryAlpha)
}
