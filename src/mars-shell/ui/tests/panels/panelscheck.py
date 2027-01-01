import os, shutil, subprocess, sys, tempfile

LOOKED_AT = [
    "design/base/Format.qml",
    "design/base/Tokens.qml",
    "design/pages/SettingsPage.qml",
    "design/parts/store/PlanSheet.qml",
    "design/pictures/Avatar.qml",
    "design/surfaces/RequestDialog.qml",
    "installer/InstallWifi.qml",
    "installer/WifiFailure.qml",
    "installer/InstallerWords.qml",
    "panels/explorer/ExplorerDrives.qml",
    "panels/files/FileMenu.qml",
    "panels/inbox/accounts/AccountsPage.qml",
    "panels/inbox/chat/compose/ComposeFile.qml",
    "panels/inbox/chat/compose/ComposeTyping.qml",
    "panels/inbox/chat/compose/Composer.qml",
    "panels/inbox/chat/compose/PastedFiles.qml",
    "panels/inbox/chat/compose/PollForm.qml",
    "panels/inbox/chat/mail/NewMailPage.qml",
    "panels/inbox/chat/messages/MessageGlyphs.qml",
    "panels/inbox/chat/thread/ThreadDetails.qml",
    "panels/inbox/status/StatusComposer.qml",
    "panels/inbox/status/StatusViewer.qml",
    "panels/wifi/WifiOtherPage.qml",
    "power/PowerChargeLimit.qml",
    "settings/devices/AddPrinterDialog.qml",
    "settings/security/AddAccountDialog.qml",
    "settings/security/AllowPortDialog.qml",
    "settings/security/ChangePasswordDialog.qml",
    "settings/security/SetPasswordDialog.qml",
    "sound/SoundDevicePage.qml",
    "sound/SoundNames.qml",
]
DRAWN_ONLY = """AccountRow AurUpdates AvailabilityMark BalanceRow Button ChatView CheckLine ComposeHistory ComposeStrip ComposeStrips
    ConfirmDialog DetailsBody Divider EmojiOffer FaceViewer FadeEdges FileBrowser Footer Gap Glyph GlyphButton
    Group Hairline Header InstallChoiceLine InstallStep LinkPreview MailDraft Menu NewsNote
    Page PageKeys PageTitle Pages Pending PillButton PlaceForm PlaceRow PlanPackage PlanRemoval Power QuietLine Reorder
    ReplyDraft RoundedBox RowGroup RowReveal ScheduleMenu ScrollBox Segmented SettingsRow SettingsSubpage SidePane
    Slider Sound SoundParamRow Spinner StatusTop Txt WifiCard""".split()
SINGLETONS = """Core Feels Format IconTheme InstallerWifi InstallerWords Launch Motion PillLimit Shell Theme
    Tokens""".split()

here = os.path.dirname(os.path.abspath(__file__))
qml = os.path.join(here, "../../qml")
with tempfile.TemporaryDirectory(prefix="mars-panels-check-") as scratch:
    for path in LOOKED_AT:
        with open(os.path.join(qml, path)) as real, open(os.path.join(scratch, os.path.basename(path)), "w") as copy:
            copy.write(real.read().replace("qrc:/fonts/", f"file://{os.path.realpath(qml)}/../fonts/"))
    for name in os.listdir(here):
        if name.endswith(".qml") and name != "Part.qml":
            shutil.copy(os.path.join(here, name), scratch)
    for name in DRAWN_ONLY:
        shutil.copy(os.path.join(here, "Part.qml"), os.path.join(scratch, name + ".qml"))
    with open(os.path.join(scratch, "qmldir"), "w") as listing:
        listing.writelines(f"singleton {name} 1.0 {name}.qml\n" for name in SINGLETONS)
    offscreen = dict(os.environ, QT_QPA_PLATFORM="offscreen", QML_DISABLE_DISK_CACHE="1")
    sys.exit(subprocess.run(["/usr/lib/qt6/bin/qmltestrunner", "-silent", *sys.argv[1:], "-input", scratch], env=offscreen).returncode)
