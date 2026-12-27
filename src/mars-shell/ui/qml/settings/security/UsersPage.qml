pragma ComponentBehavior: Bound
import QtQuick

SettingsPage {
    id: page

    readonly property var users: usersTopic.data
    readonly property bool known: users.me !== undefined
    readonly property var me: users.me ?? null
    readonly property var others: users.others ?? []
    readonly property bool amAdmin: me?.admin ?? false
    readonly property var signingIn: (me ? [me] : []).concat(others).filter(person => person.signs_in)
    readonly property bool severalSignIn: signingIn.length > 1
    readonly property HeldPick firstPick: HeldPick { inEffect: page.users.first ?? page.lastUsed }
    readonly property int lastUsed: -1
    property int pictureRound: 0
    readonly property string myPicture: !me || me.picture === "" ? "" : pictureRound > 0 ? `${me.picture}?${pictureRound}` : me.picture

    onOthersChanged: order.follow(others.map(person => String(person.uid)))
    Component.onCompleted: order.follow(others.map(person => String(person.uid)))

    function choosePicture(): void {
        pictureChoice.run("", done => page.run("users.set_picture", {}, (ok, reply) => {
            done(ok, reply)
            if (ok && reply.path)
                page.pictureRound += 1
        }))
    }
    function rename(text: string): var {
        run("users.set_name", { name: text.trim() }, (ok, reply) => nameEdit.resolve(ok ? "" : Format.failure(reply)))
        return null
    }

    Topic { id: usersTopic; name: "users/all" }
    InFlight { id: pictureChoice }
    KeyOrder { id: order }
    RowAccordion {
        id: opening
        box: page.scroller
    }
    InlineEdit {
        id: nameEdit
        slot: hero.nameSlot
        textAlign: 0
        textSize: Tokens.headline
        commit: text => page.rename(text)
    }
    aside: [
        ChangePasswordDialog { id: passwordDialog },
        AddAccountDialog { id: addDialog },
        SetPasswordDialog { id: setPasswordDialog },
        Menu { id: menu },
        RemoveAccountDialog {
            id: removeDialog
            onConfirmed: (uid, deletesFiles) => page.run("users.remove", { uid: uid, delete_files: deletesFiles }, null)
        }
    ]

    listShown: page.known

    EmptyState {
        visible: page.known && page.me === null
        glyph: Tokens.glyphAccounts
        text: "The accounts service isn’t running, so accounts can’t be shown."
    }
    SettingsGroup {
        visible: page.me !== null
        AccountHero {
            id: hero
            name: Format.personName(page.me)
            about: [page.me?.full_name ? page.me.name : "", page.amAdmin ? "Administrator" : ""].filter(part => part !== "").join(" · ")
            picture: page.myPicture
            choosing: pictureChoice.running
            renaming: nameEdit.editing
            editInset: nameEdit.field.pad
            onPictureAsked: page.choosePicture()
            onRenameAsked: nameEdit.begin(hero.name)
        }
        SettingsRow {
            objectName: "users.password"
            title: "Change password…"
            clickable: true
            focusable: true
            onClicked: passwordDialog.ask()
        }
    }
    Header { text: "Other people"; visible: page.me !== null }
    SettingsGroup {
        visible: page.me !== null
        Repeater {
            model: order
            OtherAccountRow {
                id: row
                person: page.others.find(other => String(other.uid) === key) ?? ({})
                canManage: page.amAdmin
                accordion: opening
                onAdminAsked: (on, done) => page.run("users.set_admin", { uid: person.uid, on: on }, done)
                onPasswordAsked: setPasswordDialog.ask(person.uid, row.shownName)
                onRemoveAsked: removeDialog.ask(person.uid, row.shownName, person.name, person.home)
            }
        }
        SettingsRow {
            objectName: "users.add"
            lead: Tokens.glyphAddPerson
            title: "Add someone…"
            sub: page.amAdmin ? "" : "Only an administrator can add or change other people"
            titleColor: Theme.accent
            enabled: page.amAdmin
            clickable: true
            focusable: true
            onClicked: addDialog.ask()
        }
    }
    Header { text: "Signing in"; visible: page.severalSignIn }
    SettingsGroup {
        visible: page.severalSignIn
        SettingsRow {
            objectName: "users.first"
            title: "When the computer starts, show"
            sub: page.amAdmin ? "Everyone can still be picked on the lock screen" : "Only an administrator can change this"
            enabled: page.amAdmin
            pickMenu: menu
            pickOptions: [["Whoever used it last", page.lastUsed]].concat(page.signingIn.map(person => [Format.personName(person), person.uid]))
            pickChosen: page.firstPick.shown
            onPickMade: picked => page.firstPick.choose(picked, (asked, done) => page.run("users.set_first", { uid: asked === page.lastUsed ? null : asked }, done))
        }
    }
}
