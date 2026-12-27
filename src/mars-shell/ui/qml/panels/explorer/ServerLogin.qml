pragma ComponentBehavior: Bound
import QtQuick

Column {
    id: login

    property var ask: null
    property bool guest: false
    property string remember: "forever"
    readonly property var asks: ask?.asks ?? []
    readonly property bool asksUser: !guest && asks.includes("user")
    readonly property bool asksDomain: !guest && asks.includes("domain")
    readonly property bool asksPassword: !guest && asks.includes("password")
    readonly property bool ready: !asksUser || userField.text !== ""
    readonly property var keeps: [{ key: "never", name: "Never" }, { key: "session", name: "Until Log Out" },
                                  { key: "forever", name: "Always" }]
    signal answered(var answer)

    function start(): void {
        guest = false
        userField.setText(ask?.user ?? "")
        domainField.setText(ask?.domain ?? "")
        passwordField.clear()
        focusFirst()
    }
    function focusFirst(): void {
        if (asksUser && userField.text === "")
            userField.focusField()
        else if (asksPassword)
            passwordField.focusField()
        else if (asksUser)
            userField.focusField()
    }
    function answer(): void {
        if (!ready)
            return
        if (guest) {
            answered({ anonymous: true })
            return
        }
        const given = { remember: ask?.remember ? remember : "never" }
        if (asksUser)
            given.user = userField.text
        if (asksDomain)
            given.domain = domainField.text
        if (asksPassword)
            given.password = passwordField.text
        passwordField.clear()
        answered(given)
    }

    spacing: Tokens.fieldGap

    Txt {
        width: parent.width
        role: "sub"
        wrapMode: Text.Wrap
        visible: text !== ""
        text: login.ask?.message ?? ""
    }
    CheckLine {
        visible: login.ask?.anonymous === true
        text: "Connect as a guest"
        chosen: login.guest
        onToggled: login.guest = !login.guest
    }
    Field {
        id: userField
        objectName: "serverConnect.user"
        width: parent.width
        visible: login.asksUser
        placeholder: "User"
        onAccepted: login.answer()
    }
    Field {
        id: domainField
        objectName: "serverConnect.domain"
        width: parent.width
        visible: login.asksDomain
        placeholder: "Domain"
        onAccepted: login.answer()
    }
    Field {
        id: passwordField
        objectName: "serverConnect.password"
        width: parent.width
        visible: login.asksPassword
        password: true
        placeholder: "Password"
        onAccepted: login.answer()
    }
    RenameOption {
        width: parent.width
        visible: login.asksPassword && login.ask?.remember === true
        label: "Remember"
        Segmented {
            Accessible.name: "Remember"
            choices: login.keeps
            chosen: login.remember
            onPicked: key => login.remember = key
        }
    }
}
