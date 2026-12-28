pragma ComponentBehavior: Bound
pragma Singleton
import QtQuick
import QtCore

QtObject {
    id: tokens

    readonly property var fonts: fontsTopic.data
    readonly property string fontText: appliedFont(fonts.text, textFace, "Geist")
    readonly property string fontMono: appliedFont(fonts.code, codeFace, "GeistMono Nerd Font Propo")
    readonly property string fontGlyph: "GeistMono Nerd Font Propo"
    readonly property string fontMarsIcons: marsIconsFace.name
    readonly property int marsIconsFirst: 0x100000
    readonly property int privateUseFirst: 0xE000
    readonly property int privateUseLast: 0xF8FF
    readonly property int privateUsePlanesFirst: 0xF0000
    readonly property Topic fontsTopic: Topic { name: "fonts" }
    readonly property real textScale: fonts.size?.shown ?? 1
    readonly property real barScale: fonts.size?.factor ?? 1
    readonly property Topic windowsTopic: Topic { name: "windows" }
    readonly property Topic cornersTopic: Topic { name: "corners" }
    readonly property Topic barTopic: Topic { name: "bar" }
    readonly property Topic appsTopic: Topic { name: "apps" }
    readonly property bool tintedAppIcons: appsTopic.data.icon_color === "tinted"
    readonly property string tintedIconsFile: tintedAppIcons ? appsTopic.data.tinted_icons ?? "" : ""
    onTintedIconsFileChanged: IconTheme.readTintedIcons(tintedIconsFile)
    readonly property int appIconSmall: 24
    readonly property int appIconStack: 20
    readonly property int appIconStackOverlap: 5
    readonly property int appIconStackMost: 3
    readonly property real appIconTintTop: 0.34
    readonly property real appIconTintBottom: 0.2
    readonly property real appIconDarkShare: 0.28
    readonly property real appIconLightShare: 0.8
    readonly property color appIconTileTop: tintedAppIcons ? Theme.mixEvenly(Theme.bg, Theme.accent, appIconTintTop) : Theme.surface
    readonly property color appIconTileBottom: tintedAppIcons ? Theme.mixEvenly(Theme.bg, Theme.accent, appIconTintBottom) : Theme.surface
    readonly property color appIconLightInk: tintedAppIcons ? Theme.mix(Theme.accent, Qt.rgba(1, 1, 1, 1), appIconLightShare) : Theme.fg
    readonly property color appIconDarkInk: Theme.mix(Theme.accent, Theme.bg, appIconDarkShare)
    readonly property var corners: cornersTopic.data
    readonly property FontLoader textFace: FontLoader { source: tokens.fileUrl(tokens.fonts.text?.file) }
    readonly property FontLoader codeFace: FontLoader { source: tokens.fileUrl(tokens.fonts.code?.file) }
    readonly property FontLoader marsIconsFace: FontLoader { source: "qrc:/fonts/MarsIcons.ttf" }
    readonly property int caption: textSized(11)
    readonly property int secondary: textSized(12)
    readonly property int body: textSized(13)
    readonly property int title: textSized(14)
    readonly property int headline: textSized(16)
    readonly property int display: textSized(26)
    readonly property int figure: textSized(40)
    readonly property real bodyClass: 14.3 * textScale
    readonly property int glyph: textSized(16)
    readonly property string fontEmoji: "emoji"
    readonly property real emojiScale: 1.25
    readonly property int emojiLarge: textSized(34)
    readonly property int glyphVacant: textSized(30)
    readonly property int weight: Font.Normal
    readonly property real secondaryAlpha: 0.6
    readonly property real tertiaryAlpha: 0.45

    readonly property int card: corners.card ?? 0
    readonly property int window: corners.window ?? 0
    readonly property int pad: 10
    readonly property int menuPad: 6
    readonly property int menuRowHeight: textSized(30)
    readonly property int cardPad: 16
    readonly property int relatedGap: 6
    readonly property int trailGap: 10
    readonly property int gripInset: 6
    readonly property int cardFrame: 2 * (pad + 1)
    readonly property int rowInset: 10
    readonly property int headerAbove: 14
    readonly property int headerBelow: 6
    readonly property int headerBox: textSized(24)
    readonly property int footerAbove: 6
    readonly property real control: controlCorner(controlReference)
    readonly property real small: smallCorner(smallReference)
    readonly property real block: Math.max(control, halfPixel(card * blockShare))
    readonly property real blockShare: 0.64
    readonly property int pill: 999
    readonly property int controlReference: 30
    readonly property int smallReference: 24
    readonly property bool sharpCorners: corners.level === "sharp"
    readonly property real menuCorner: sharpCorners ? card : small + menuPad
    readonly property var defaultCorners: corners.defaults ?? ({})
    readonly property real defaultCard: defaultCorners.card ?? card
    readonly property real defaultWindow: defaultCorners.window ?? window
    readonly property real defaultMenuCorner: (defaultCorners.small ?? small) + menuPad

    readonly property bool windowsFloat: windowsTopic.data.layout?.choice === "floating" && windowsTopic.data.layout.float_installed === true
    readonly property var windowGlass: windowsTopic.data.glass ?? ({})
    readonly property var panelGlass: windowsTopic.data.panel_glass ?? ({})
    readonly property bool glassLensDraws: windowsTopic.data.lens_draws ?? false
    readonly property int glassGroundFrosted: 85
    readonly property real glassAlpha: (panelGlass.ground ?? glassGroundFrosted) / 100
    readonly property real windowGlassAlpha: (windowGlass.ground ?? glassGroundFrosted) / 100
    readonly property real hairlineAlpha: 0.16
    readonly property real glassRimLit: 0.55
    readonly property real glassRimDarkPlain: 0.14
    readonly property real glassRimLightPlain: 0.35
    readonly property bool glassRimFromShell: !!panelGlass.rim && !glassLensDraws
    readonly property bool glassEdgeFromLens: !!panelGlass.rim && glassLensDraws
    readonly property real glassRimDark: glassRimFromShell ? glassRimLit : glassRimDarkPlain
    readonly property real glassRimLight: glassRimFromShell ? glassRimLit : glassRimLightPlain
    readonly property bool windowGlassRimFromShell: !!windowGlass.rim && !glassLensDraws
    readonly property real windowGlassRimDark: windowGlassRimFromShell ? glassRimLit : glassRimDarkPlain
    readonly property real windowGlassRimLight: windowGlassRimFromShell ? glassRimLit : glassRimLightPlain
    readonly property real glassRimFloor: 0.2
    readonly property int windowRimThickness: 2
    readonly property real windowRimIdleAlpha: 0.667
    readonly property int windowRimMs: 539
    readonly property real pressDentReach: 80
    readonly property real pressDentDepth: 0.03
    readonly property int pressDentInMs: 58
    readonly property int pressDentOutMs: 183
    readonly property real glassRimWidth: 1.5
    readonly property real glassSheenDark: 0
    readonly property real glassSheenLight: 0
    readonly property int glassSheenDepth: 64
    readonly property real glassShadeDark: 0
    readonly property real glassShadeLight: 0
    readonly property int glassShadeWidth: 12
    readonly property var shadow: [[12, 36, 0.22], [1, 3, 0.14]]
    readonly property var shadowRoom: [36, 24, 48]
    readonly property var shadowPacked: [[6, 16, 0.12], [1, 2, 0.1]]
    readonly property var shadowPackedRoom: [16, 10, 22]
    readonly property var shadowMenu: [[8, 24, 0.2], [0, 0, 0]]
    readonly property var shadowMenuRoom: [24, 16, 32]
    readonly property var shadowArt: [[8, 22, 0.4], [0, 0, 0]]
    readonly property var shadowArtLow: [[3, 8, 0.25], [0, 0, 0]]
    readonly property var shadowLifted: [[8, 24, 0.45], [0, 0, 0]]
    readonly property var shadowLiftedRoom: [24, 16, 32]
    readonly property real scrimAlpha: 0.28

    readonly property real hover: 0.05
    readonly property real hoverBare: 0.08
    readonly property real fill: 0.07
    readonly property real selected: 0.12
    readonly property real flashWash: 0.22
    readonly property real divider: 0.10
    readonly property real trackAlpha: 0.15
    readonly property real badgeAlpha: 0.13
    readonly property real glyphAlpha: 0.65
    readonly property real quietAlpha: 0.3
    readonly property real scrollbarAlpha: 0.35
    readonly property real stickyAlpha: 0.94
    readonly property real pausedAlpha: 0.5
    readonly property real awayAlpha: 0.35
    readonly property real focusAlpha: 0.55
    readonly property real focusRingAlpha: 0.55
    readonly property int focusRingWidth: 2
    readonly property real fillFocus: 0.09
    readonly property real iconAlpha: 0.5
    readonly property real heroIconAlpha: 0.7
    readonly property real buttonGlyphAlpha: 0.55
    readonly property real switchOffAlpha: 0.2
    readonly property real indicatorAlpha: 0.3
    readonly property real disabledAlpha: 0.45
    readonly property real codeTypedAlpha: 0.4
    readonly property int codeTracking: 3
    readonly property real placeholderAlpha: 0.25
    readonly property color selection: "#205291"

    readonly property int slideMs: 220
    readonly property int pageShift: 60
    readonly property int stateMs: 150
    readonly property int flashHoldMs: 700
    readonly property int beatMs: 600
    readonly property real screenFlashAlpha: 0.4
    readonly property int screenFlashEdge: 10
    readonly property real screenFlashEdgeDarker: 2.5
    readonly property int screenFlashArriveMs: 120
    readonly property int screenFlashLeaveMs: 380
    readonly property int screenFlashGoneMs: 1000
    readonly property var screenFlashColours: ({ yellow: "#FFD60A", white: "#FFFFFF", orange: "#FF9F0A", green: "#30D158", blue: "#0A84FF", pink: "#FF5FA2" })
    readonly property int scrollIndicatorMs: 900
    readonly property int revealSteadyMs: 64
    readonly property int layerFadeMs: 160
    readonly property int freezeMs: 420
    readonly property int revealMs: 320
    readonly property int lensLift: 6

    readonly property int fieldHeight: textSized(32)
    readonly property int heroHeight: textSized(40)
    readonly property int heroText: textSized(18)
    readonly property int fieldPad: 10
    readonly property int chipHeight: textSized(20)
    readonly property int heroPad: 16
    readonly property int iconSize: textSized(16)
    readonly property int iconGap: 6
    readonly property int heroIconGap: 12
    readonly property int buttonHeight: textSized(30)
    readonly property int iconButton: 24
    readonly property int sliderKnob: 16
    readonly property int sliderTrack: 4
    readonly property int switchKnob: 18
    readonly property int switchColumn: textSized(76)
    readonly property int pickColumn: textSized(112)
    readonly property int multilineLines: 6
    readonly property int caretBlinkMs: 1200
    readonly property int caretBlinkTimeoutMs: 10000
    readonly property int switchSquish: 5
    readonly property int switchColorMs: 200

    readonly property int statusWidth: 280
    readonly property int statusInset: 28
    readonly property int statusGap: 6

    readonly property int barHeight: barSized(30)
    readonly property int barTop: barTopic.data.shape === "floating" ? hyprGapsOut : 0
    readonly property int barReach: barTop + barHeight
    readonly property int windowMoveBand: 56
    readonly property int barCorner: window > 0 ? window + hyprBorder : 0
    readonly property int barModuleHeight: barSized(22)
    readonly property int barTextInset: 6
    readonly property int barInUseSide: barSized(16)
    readonly property int barInUseGlyph: barSized(11)
    readonly property int barSide: 15
    readonly property int barIslandHeight: barSized(24)
    readonly property int barText: barSized(12)
    readonly property int barLogoSize: barSized(18)
    readonly property int barCupSize: barSized(13)
    readonly property int barBatteryGap: 4
    readonly property real barStripEdgeShare: 0.3
    readonly property int barPreviewRows: 3
    readonly property real barPreviewLeastFit: 0.6
    readonly property int gap: 8
    readonly property int lift: -8

    readonly property int releaseMs: 60000
    readonly property int warmAfterMs: 1500

    readonly property int leadIcon: 24
    readonly property int appRowIcon: 36
    readonly property int rowPad: 16

    readonly property size pickerMin: Qt.size(720, 440)
    readonly property size pickerFirst: Qt.size(1000, 640)
    readonly property int pickerListLeast: 360
    readonly property int pickerAcceptMost: 260
    readonly property real pickerMostOfOutput: 0.9
    readonly property int pickerSide: 200
    readonly property int pickerSideLeast: 150
    readonly property int pickerSideMost: 320
    readonly property int pickerPreview: 236
    readonly property int pickerPreviewLeast: 200
    readonly property int pickerPreviewWidest: 640
    readonly property int pickerColumnsPreview: 220
    readonly property int pickerRow: textSized(30)
    readonly property int pickerColumnRow: textSized(28)
    readonly property int pickerLead: 18
    readonly property int pickerTick: 16
    readonly property int pickerTool: 28
    readonly property int pickerSearchWidth: 170
    readonly property int pickerCrumbMost: 180
    readonly property int pickerCurrentLeast: 120
    readonly property int pickerModifiedColumn: 128
    readonly property int pickerSizeColumn: 72
    readonly property int pickerKindColumn: 112
    readonly property int pickerCell: 112
    readonly property int pickerCellPicture: 64
    readonly property int pickerJustNowTile: 92
    readonly property int pickerJustNowPicture: 44
    readonly property int pickerJustNowMost: 6
    readonly property int pickerPreviewPicture: 150
    readonly property int pickerPreviewPictureMost: 320
    readonly property int pickerPreviewMost: 520
    readonly property int pickerQuickLook: 360
    readonly property real pickerQuickLookOfOutput: 0.8
    readonly property int previewPlay: 44
    readonly property int pickerFanned: 96
    readonly property int pickerFanDegrees: 6
    readonly property int pickerColumnLeast: 150
    readonly property int pickerColumn: 250
    readonly property int pickerColumnMost: 480
    readonly property int pickerColumnRowRoom: 78
    readonly property int pickerJumpWidth: 440
    readonly property int pickerJumpSuggestions: 6
    readonly property int pickerTypeAheadMs: 800
    readonly property int searchSettleMs: 50
    readonly property int noticeMs: 6000
    readonly property int doneNoteMs: 2000
    readonly property int pickerPeekLines: 14
    readonly property int pickerSaveBox: 470
    readonly property int pickerSaveColumn: 434
    readonly property int pickerSaveLabel: 64
    readonly property string glyphHome: "\u{F06A1}"
    readonly property string glyphDesktop: "\u{F0379}"
    readonly property string glyphDownloads: "\u{F0B8F}"
    readonly property string glyphPictures: "\u{F0976}"
    readonly property string glyphVideos: "\u{F0230}"
    readonly property string glyphFolderOutline: "\u{F0256}"
    readonly property string glyphNewFolder: "\u{F0B9D}"
    readonly property string glyphDrive: "\u{F02CA}"
    readonly property string glyphNetworkFolder: "\u{F0C81}"
    readonly property string glyphParent: "\u{F005D}"
    readonly property string glyphListView: "\u{F0279}"
    readonly property string glyphGridView: "\u{F11D9}"
    readonly property string glyphColumnsView: "\u{F1487}"
    readonly property string glyphResize: "\u{F045D}"
    readonly property string glyphFileOutline: "\u{F0224}"
    readonly property string glyphFileImage: "\u{F0EB0}"
    readonly property string glyphFileVideo: "\u{F0E2C}"
    readonly property string glyphFileAudio: "\u{F0E2A}"
    readonly property string glyphFileDocument: "\u{F09EE}"
    readonly property string glyphFileTable: "\u{F0C7F}"
    readonly property string glyphFileSlides: "\u{F0229}"
    readonly property string glyphFileText: "\u{F09ED}"
    readonly property string glyphFileCode: "\u{F102B}"
    readonly property string glyphFileArchive: "\u{F07B9}"
    readonly property string glyphFileBroken: "\u{F0DC7}"
    readonly property string glyphClock: "\u{F0150}"
    readonly property string glyphFolderDownload: "\u{F024D}"
    readonly property string glyphFolderMusic: "\u{F1359}"
    readonly property string glyphFolderImage: "\u{F024F}"
    readonly property string glyphFolderPlay: "\u{F19FA}"
    readonly property string glyphFolderText: "\u{F0C82}"
    readonly property string glyphFolderFile: "\u{F19F6}"
    readonly property string glyphFolderAccount: "\u{F024C}"
    readonly property string glyphFolderWrench: "\u{F19FC}"
    readonly property int textIndent: 48
    readonly property string glyphNext: "\u{F0142}"
    readonly property string glyphBack: "\u{F0141}"
    readonly property string glyphRemove: "\u{F0376}"
    readonly property string glyphGrip: "\u{F01DD}"
    readonly property string glyphOutward: "\u{F03CC}"
    readonly property string glyphLaptop: "\u{F0322}"

    readonly property int panelWidth: 340
    readonly property int groupGap: 14
    readonly property int markGap: 8
    readonly property int chevronGap: 6
    readonly property int chevronWidth: 12
    readonly property int disclosureOverhang: 6
    readonly property int controlGap: 6
    readonly property int timedChoiceGap: 4
    readonly property int fieldGap: 8
    readonly property int navBarHeight: textSized(28)
    readonly property int navHeight: navBarHeight + pad
    readonly property int subPageMinHeight: 80
    readonly property int tallPageMaxHeight: 560
    readonly property int panelErrorMs: 8000
    readonly property int hotspotErrorMs: 10000
    readonly property int networkListMax: 330
    readonly property int savedListMax: 450
    readonly property int wifiPageMax: 820
    readonly property int qrPad: 14
    readonly property int qrQuietModules: 4
    readonly property int qrBig: 3
    readonly property int qrCaptionGap: 8
    readonly property int qrAbove: 12
    readonly property int placesSearchFrom: 8
    readonly property int popupWidth: 320
    readonly property int devicePicture: 128
    readonly property int extensionPicture: 44
    readonly property int nearbyPicture: 224
    readonly property int noSeq: -1
    readonly property int overlaysBar: -1
    readonly property int subLeadGap: 4
    readonly property color inUseGround: "#4FBE60"
    readonly property color inUseInk: "white"
    readonly property int inUseInset: 4
    readonly property int inUseGap: 4
    readonly property int heroAbove: 4
    readonly property int heroCompactBelow: 10
    readonly property int heroInset: 8
    readonly property int heroEnd: 4
    readonly property int copiedMs: 1400
    readonly property int typingPauseMs: 250
    readonly property int dictationWidth: 600
    readonly property int dictationHeight: 720
    readonly property int appSide: 20
    readonly property int appTop: 18
    readonly property int appTopbarBelow: 12
    readonly property int appPageTop: 4
    readonly property int appPageBottom: 24
    readonly property int emptyAbove: 48
    readonly property int emptyInline: 16
    readonly property string glyphError: "\u{F0026}"
    readonly property int historyLines: 2
    readonly property int maskedLength: 12
    readonly property int hotspotNameMax: 32
    readonly property int hotspotPasswordMax: 63

    readonly property int workspaceLabelPad: 1
    readonly property int workspaceMinSlot: 9
    readonly property int workspaceActiveExtra: 46
    readonly property int workspaceMargin: 5
    readonly property int workspaceHoverReach: 4

    readonly property int osdWidth: textSized(264)
    readonly property int osdHeight: textSized(50)
    readonly property int osdStretchMax: 16
    readonly property int osdBottomGap: 112
    readonly property int osdHoldMs: 1500
    readonly property real osdStretchKick: 230
    readonly property real osdPopKick: 4.4
    readonly property real osdWobbleKick: 2.8
    readonly property int osdIconHit: 46
    readonly property real osdScrollStep: 0.03
    readonly property int osdIconX: 18
    readonly property int osdBarStart: 54
    readonly property int osdBarEnd: 62
    readonly property int osdTextEnd: 22
    readonly property int osdNumberGap: 20
    readonly property int osdMoveSlop: 4
    readonly property int osdLift: 6
    readonly property real osdDragStretch: 0.45
    readonly property real osdStretchSquash: 0.18
    readonly property int osdBarThin: 5
    readonly property int osdBarGrowth: 3
    readonly property real osdMuteFade: 0.6
    readonly property real osdNumberAlpha: 0.85
    readonly property real osdMutedNumberDrop: 0.45
    readonly property real osdTextAlpha: 0.9

    readonly property int badgeLarge: 56
    readonly property int authWidth: 380
    readonly property int authPadTop: 24
    readonly property int authPadSide: 24
    readonly property int authPadBottom: 18
    readonly property int authBadgeBelow: 14
    readonly property int authLineGap: 6
    readonly property int authFollowsWithin: 2000
    readonly property int authQuietFor: 800
    readonly property int authMessageMax: textSized(170)
    readonly property int authFieldAbove: 16
    readonly property int authStatusAbove: 8
    readonly property int authStatusHeight: textSized(16)
    readonly property int authButtonsAbove: 16
    readonly property int authButtonGap: 10
    readonly property int authButtonHeight: textSized(32)
    readonly property int authMarkOverhang: 5
    readonly property int authDetailsAbove: 10
    readonly property int authChoiceAbove: 8
    readonly property real shakeKick: 900

    readonly property int powerGlyphColumn: 40
    readonly property int powerGlyphSize: 34
    readonly property int powerCupSize: 36
    readonly property int powerGlyphGap: 12
    readonly property int powerSectionGap: 12
    readonly property int powerSmallGap: 8
    readonly property int powerRowGap: 10
    readonly property int powerHintGap: 6
    readonly property int powerChartHeight: 64
    readonly property int powerAxisGap: 4
    readonly property int powerFactsColumnGap: 16
    readonly property int powerFactsRowGap: 4
    readonly property int powerTileGlyph: 20
    readonly property int powerSwitchGlyph: 22
    readonly property real powerHoverAlpha: 0.8

    readonly property int countHeight: textSized(18)
    readonly property string glyphInbox: "\u{F0361}"
    readonly property string glyphAccessibility: "\u{F29A}"
    readonly property string glyphAccounts: "\u{F0B55}"
    readonly property string glyphArchive: "\u{F120E}"
    readonly property string glyphStarred: "\u{F04D2}"
    readonly property string glyphPin: "\u{F0403}"
    readonly property string glyphMuted: "\u{F009B}"
    readonly property string glyphDown: "\u{F0140}"
    readonly property string glyphUp: "\u{F0143}"
    readonly property string glyphFilter: "\u{F0236}"
    readonly property string glyphSearch: "\u{F0349}"
    readonly property string glyphVoiceCall: "\u{F03F2}"
    readonly property string glyphDialpad: "\u{F061C}"
    readonly property string glyphCallIn: "\u{F03F7}"
    readonly property string glyphCallOut: "\u{F03FB}"
    readonly property string glyphCallMissed: "\u{F03FA}"
    readonly property string glyphCallDeclined: "\u{F10BC}"
    readonly property string glyphVoicemail: "\u{F057D}"
    readonly property string glyphVideoCall: "\u{F0567}"
    readonly property string glyphVideoOff: "\u{F0568}"
    readonly property string glyphCamera: "\u{F05A0}"
    readonly property string glyphMic: "\u{F036C}"
    readonly property string glyphMicOff: "\u{F036D}"
    readonly property string glyphShareScreen: "\u{F1483}"
    readonly property string glyphHand: "\u{F1821}"
    readonly property string glyphAddPerson: "\u{F0014}"
    readonly property string glyphReact: "\u{F01F5}"
    readonly property string glyphHangUp: "\u{F03F5}"
    readonly property string glyphCollapse: "\u{F0615}"
    readonly property string glyphExpand: "\u{F0616}"
    readonly property int roundControl: 44
    readonly property int roundControlCompact: 36
    readonly property int roundControlGlyph: 20
    readonly property int roundControlCaptionGap: 4
    readonly property int roundChoice: 52
    readonly property int roundChoiceGlyph: 24
    readonly property int roundChoiceNameGap: 6
    readonly property int shutter: 60
    readonly property int shutterRing: 3
    readonly property int shutterGap: 4
    readonly property int shutterStop: 24
    readonly property int shutterSideGap: 24
    readonly property real shutterStopFrom: 0.5
    readonly property real viewfinderFlashAlpha: reducedMotion ? 0.3 : 0.8
    readonly property real viewfinderAspect: 16 / 9
    readonly property int resizeGrip: 18
    readonly property int paneEdge: 8
    readonly property int backdropPhotoPx: 12
    readonly property string glyphClose: "\u{F0156}"
    readonly property string glyphPlus: "\u{F0415}"
    readonly property string glyphMinus: "\u{F0374}"
    readonly property string glyphTune: "\u{F062E}"
    readonly property string glyphHistory: "\u{F02DA}"
    readonly property int inboxPeekWidth: 380
    readonly property int inboxThreadHeight: 420
    readonly property int inboxWindowWidth: 1100
    readonly property int inboxWindowHeight: 760
    readonly property int inboxSide: 330
    readonly property int inboxSideLeast: 260
    readonly property int inboxSideMost: 480
    readonly property int inboxPaneLeast: 380
    readonly property int inboxSearchSettleMs: 160
    readonly property int inboxDraftSaveMs: 2500
    readonly property real textZoomStep: 0.1
    readonly property int textZoomStepsDown: 2
    readonly property int textZoomStepsUp: 6
    readonly property int textLeast: 10
    readonly property int inboxMoreReach: 200
    readonly property int inboxPage: 80
    readonly property int inboxPeekPage: 20
    readonly property int inboxPeekListHeight: 448
    readonly property int faceS: 28
    readonly property int faceM: 36
    readonly property int faceL: 44
    readonly property int faceXL: 72
    readonly property int faceXXL: 96
    readonly property int inboxVacancyAbove: 28
    readonly property int inboxVacancySide: 16
    readonly property int chatRowPad: 10
    readonly property int chatAvatarGap: 12
    readonly property int chatTailGap: 8
    readonly property int chatMarkGap: 4
    readonly property real chatUnreadLineAlpha: 0.85
    readonly property int threadHeadGap: 10
    readonly property int threadHeadBelow: 12
    readonly property int threadHeadButton: 32
    readonly property int callFailureMs: 4000
    readonly property int inboxSideTop: 18
    readonly property int inboxSideX: 10
    readonly property int inboxSideInset: 4
    readonly property int inboxFootGap: 6
    readonly property int inboxPaneX: 18
    readonly property int inboxPaneTop: 14
    readonly property int inboxPaneBottom: 16
    readonly property int callFaceGap: 12
    readonly property int callPicked: 40
    readonly property int callInset: 6
    readonly property int callStagePad: 14
    readonly property int callNameGap: 2
    readonly property int callControlGap: 12
    readonly property int callTileGap: 2
    readonly property int callGroupPictures: 4
    readonly property int callVoiceWidth: 288
    readonly property int callVideoWidth: 400
    readonly property int callTallWidth: 330
    readonly property int callCompactWidth: 232
    readonly property int callBarWords: 104
    readonly property int callMinWidth: 320
    readonly property real callRoomShare: 0.55
    readonly property real callWideAspect: 4 / 3
    readonly property real callGroupAspect: 1
    readonly property real callAspectMin: 0.5
    readonly property real callAspectMax: 2
    readonly property real callSelfShare: 0.24
    readonly property int callSelfMin: 84
    readonly property int callTickMs: 1000
    readonly property int callPickerHeight: 230
    readonly property int callSearchSettleMs: 180
    readonly property int callReactionFrom: 12
    readonly property int callReactionTall: 56
    readonly property real callReactionColumn: 0.15
    readonly property real callReactionSpread: 0.6
    readonly property int callTonesShown: 24
    readonly property int callKeyColumns: 3
    readonly property real callTailGap: markGap / 2
    readonly property int accountsWidth: 560
    readonly property int accountsAbove: 36
    readonly property int accountsBelow: 32
    readonly property int accountsIntroBelow: 22
    readonly property int askBelow: 14
    readonly property int askSide: 14
    readonly property int askStepGap: 8
    readonly property int askStepNumber: 20
    readonly property int askStepsIndent: 22
    readonly property int qrScanTarget: 240
    readonly property int qrPairTarget: 320
    readonly property int statusFaceGap: 2
    readonly property int statusFacePadX: 3
    readonly property int statusFacePadY: 4
    readonly property int statusNameWidth: 56
    readonly property real statusNameAlpha: 0.75
    readonly property real statusMutedAlpha: 0.45
    readonly property int stripWheelStep: 48
    readonly property int statusShowMs: 5000
    readonly property var statusColours: ["#54C265", "#5696FF", "#8294CA", "#A62C71", "#90A841", "#C1A03F", "#E3A33D", "#FF7B6B", "#6E267B", "#243640", "#7ACBA5", "#26C4DC"]
    readonly property int statusPerCharMs: 45
    readonly property int statusReadFree: 80
    readonly property int statusHoldMs: 220
    readonly property int statusVoiceGlyph: 64
    readonly property int statusReplyWidth: 420
    readonly property int statusTopAbove: 12
    readonly property int statusTopX: 16
    readonly property int statusStageX: 16
    readonly property int statusStageY: 6
    readonly property int statusCaptionX: 40
    readonly property int statusFootBelow: 12
    readonly property string glyphPlay: "\u{F040A}"
    readonly property string glyphPause: "\u{F03E4}"
    readonly property string glyphStop: "\u{F04DB}"
    readonly property string glyphMore: "\u{F01D8}"
    readonly property string glyphSeen: "\u{F0208}"
    readonly property string glyphDelete: "\u{F01B4}"
    readonly property string glyphPalette: "\u{F03D8}"
    readonly property string glyphKeyboard: "\u{F030C}"
    readonly property string glyphTerminal: "\u{F018D}"
    readonly property string glyphPrompt: "\u{F07B7}"
    readonly property string glyphCopy: "\u{F018F}"
    readonly property string glyphMoveFile: "\u{F0AB9}"
    readonly property string glyphArriving: "\u{F0045}"
    readonly property string glyphEject: "\u{F01EA}"
    readonly property string glyphApps: "\u{F003B}"
    readonly property string glyphGame: "\u{F0297}"
    readonly property string glyphWindows: "\u{F05B2}"
    readonly property string glyphImage: "\u{F02E9}"
    readonly property string glyphFont: "\u{F06D6}"
    readonly property string glyphActivity: "\u{F012A}"
    readonly property int wheelNotch: 120

    readonly property int messageWords: 410
    readonly property int messageWordsNarrow: 250
    readonly property int messagePicture: 300
    readonly property int messagePictureNarrow: 240
    readonly property int messageWordsLeast: 240
    readonly property int messagePictureLeast: 240
    readonly property real messageWidestShare: 0.85
    readonly property real messageTallestShare: 0.65
    readonly property int messagePadSide: 10
    readonly property int messageActsRoom: 3 * iconButton + 8
    readonly property int messageFaceGap: 8
    readonly property int messageGap: 6
    readonly property int messageRunGap: 2
    readonly property int messageBigEmoji: 44
    readonly property int messageListTop: 4
    readonly property int messageListSide: 2
    readonly property int messageListBottom: 8
    readonly property int messageFlashMs: 1400
    readonly property int messageLinkThumb: 64
    readonly property int messageDocGlyph: 26
    readonly property int messageNearBottom: 60
    readonly property real messageMoreScreens: 1
    readonly property int messageLandAbove: 60
    readonly property real messageAwayScreens: 0.6
    readonly property real messageFarScreens: 3
    readonly property int messageSeekPages: 25
    readonly property int messageSeekWaitMs: 4000
    readonly property int memberHueCount: 8
    readonly property var memberHues: ["#e5737f", "#f0a35e", "#d9c25b", "#7cc779", "#5fc2b8", "#6aa8e8", "#a68ae8", "#e07fc4"]
    readonly property real memberHueMix: 0.78
    readonly property int composeLines: 5
    readonly property int composeGlyph: 19
    readonly property int composeButton: 34
    readonly property int mailPad: 14
    readonly property int mailGap: 8
    readonly property int mailReplyLines: 8
    readonly property int mailAttachmentWidth: 200
    readonly property int mailKeepRows: 1000000
    readonly property string glyphStar: "\u{F04CE}"
    readonly property string glyphLabel: "\u{F0316}"
    readonly property string glyphNewMail: "\u{F090C}"
    readonly property int suggestionRow: textSized(36)
    readonly property real suggestionRowsShown: 5.5
    readonly property int reactionEmoji: 20
    readonly property int findListMax: 260
    readonly property int findWhenWidth: 110
    readonly property int findSettleMs: 250
    readonly property int forwardSettleMs: 180
    readonly property int placeSettleMs: 700
    readonly property int pollMostOptions: 12
    readonly property int detailsWidth: 340
    readonly property int repliesWidth: 400
    readonly property int viewerStripThumb: 48
    readonly property int viewerStripGap: 8
    readonly property real viewerStripBlank: 0.08
    readonly property real viewerStripPerNotch: 2
    readonly property real viewerStripAside: 0.45
    readonly property real viewerStripHovered: 0.8
    readonly property int messageInfoWidth: 220
    readonly property int pollWidth: 270
    readonly property int documentWidth: 220
    readonly property int documentPage: 44
    readonly property int documentPageMax: 62
    readonly property real cornerShrink: 0.7
    readonly property int messageLandScreens: 2
    readonly property int forwardChats: 60
    readonly property int forwardRowHeight: textSized(64)
    readonly property int clockTickMs: 1000
    readonly property int previewSettleMs: 500
    readonly property string glyphReply: "\u{F045A}"
    readonly property string glyphSend: "\u{F048A}"
    readonly property string glyphAttach: "\u{F03E2}"
    readonly property int composeThumb: 40
    readonly property int messageCornerInset: 12
    readonly property int placeFewestLetters: 2
    readonly property real viewerDeepest: 4
    readonly property real viewerZoomStep: 1.25
    readonly property real viewerOneToOne: 2
    readonly property real viewerOfOutput: 0.85
    readonly property int viewerSmallest: 480
    readonly property int viewerChromeRoom: 160
    readonly property int viewerSideRoom: 144
    readonly property int viewerChromeRestMs: 1800
    readonly property color pdfPaper: "white"
    readonly property int pdfPageGap: 16
    readonly property int pdfSide: 32
    readonly property int pdfLineStep: 64
    readonly property real pdfMostZoom: 4
    readonly property real pdfLeastZoom: 0.5
    readonly property int pdfListWidth: 148
    readonly property int pdfListGap: 12
    readonly property int pdfRailDot: 6
    readonly property int pdfRailGap: 5
    readonly property int pdfRailInset: 8
    readonly property int pdfRailMostDots: 30

    readonly property int mediaWidth: 360
    readonly property int mediaArt: 72
    readonly property int mediaArtGap: 12
    readonly property real mediaArtPaused: 0.86
    readonly property var shadowArtRoom: [22, 14, 30]
    readonly property int mediaTitleEnd: 4
    readonly property int mediaLowerInset: 6
    readonly property int mediaBottomPad: 8
    readonly property int mediaSeekAbove: 2
    readonly property int mediaControl: 44
    readonly property int mediaPlay: 56
    readonly property int mediaControlGlyph: 24
    readonly property int mediaPlayGlyph: 36
    readonly property int mediaTransportGap: 18
    readonly property int mediaToggleWidth: 34
    readonly property int mediaToggleHeight: textSized(30)
    readonly property int mediaToggleGlyph: 18
    readonly property real mediaToggleGlyphAlpha: 0.7
    readonly property int mediaTabsAbove: 8
    readonly property int shortcutButton: textSized(44)
    readonly property int shortcutGlyph: textSized(20)
    readonly property int mediaSeekStep: 5
    readonly property int mediaSeekSettleMs: 150
    readonly property int mediaSeekHoldMs: 1000
    readonly property int mediaClockAnchorMs: 1000
    readonly property int mediaClockRunSecs: 60
    readonly property int mediaIdleOffBarMs: 10000
    readonly property int lyricsGlyph: 30
    readonly property int bellGlyph: 22
    readonly property int lyricsAbove: 10
    readonly property int lyricsHeight: 200
    readonly property int lyricsFade: 36
    readonly property real lyricsAnchor: 0.4
    readonly property real lyricsRoomBelow: 0.6
    readonly property int lyricsFreeMs: 3000
    readonly property int lyricsNoteMs: 1400
    readonly property int lyricsNoteInset: 6
    readonly property int lyricsPlainInset: 6
    readonly property real lyricsPlainAlpha: 0.8

    readonly property real overviewFollowRate: 25
    readonly property int overviewShotWaitMs: 300
    readonly property int overviewLiveFps: 30
    readonly property int overviewOthersFps: 10
    readonly property int overviewDragPx: 8
    readonly property int overviewPointedPx: 18
    readonly property int overviewMovedReadMs: 120
    readonly property int overviewStripOwedMost: 4
    readonly property real overviewTravelMm: 30
    readonly property real overviewFlickMmS: 100
    readonly property real overviewShotMm: 10
    readonly property int dockIcon: 48
    readonly property int dockPad: 8
    readonly property int dockEdge: 8
    readonly property int dockMarkRoom: 2
    readonly property int dockSlab: dockIcon + 2 * dockPad + dockMarkRoom
    readonly property int dockRoomAbove: 340
    readonly property int dockMarkWidth: 6
    readonly property int dockMarkFocusedWidth: 12
    readonly property int dockMarkHeight: 4
    readonly property int dockMarkGap: 3
    readonly property int dockMarkBelow: 2
    readonly property real dockMarkRing: 1.2
    readonly property int dockMarksMost: 4
    readonly property real dockPointedScale: 1.1
    readonly property real dockUnpointedAlpha: 0.6
    readonly property real dockRemovingAlpha: 0.5
    readonly property int dockRemoveRise: 72
    readonly property var dockPullPx: [0, 4, 2, 1, 0]
    readonly property real dockEdgeLightAlpha: 0.36
    readonly property int dockEdgeLightReach: 110
    readonly property int dockFlashReach: 11
    readonly property color dockFlashLight: Theme.mix(Theme.accent, Qt.rgba(1, 1, 1, 1), 0.8)
    readonly property color dockMarkLight: Theme.mix(Theme.accent, Qt.rgba(1, 1, 1, 1), 0.35)
    readonly property int dockPopupWaitMs: 400
    readonly property int dockPopupLeaveMs: 180
    readonly property int dockPopupPad: 12
    readonly property int dockNamePad: 5
    readonly property int dockPopupRise: 8
    readonly property int dockPictureHeight: 120
    readonly property real dockPictureAspect: 1.6
    readonly property int dockTitleGap: 6
    readonly property real dockMinimizedAlpha: 0.5
    readonly property int dockLiveFps: 15
    readonly property int switcherLiveFps: 30
    readonly property int switcherStillPx: 640
    readonly property int switcherStillsAtOnce: 3
    readonly property int switcherStillWaitMs: 300
    readonly property int switcherRestMs: 120
    readonly property int switcherPointerPx: 2
    readonly property real switcherShade: 0.45
    readonly property real switcherOrbitShade: 0.82
    readonly property int switcherPitch: 72
    readonly property int switcherIconRoom: 8
    readonly property real switcherPickedScale: 1.24
    readonly property int switcherLean: 4
    readonly property real switcherWaitingAlpha: 0.5
    readonly property real switcherMinimizedAlpha: 0.28
    readonly property size switcherPreviewShare: Qt.size(0.41, 0.42)
    readonly property int switcherPreviewLeast: 260
    readonly property int switcherPreviewRise: 28
    readonly property real switcherPictureCorner: 14
    readonly property size switcherOrbitShare: Qt.size(0.417, 0.375)
    readonly property size switcherCentreShare: Qt.size(0.44, 0.45)
    readonly property size switcherMoonShare: Qt.size(0.11, 0.125)
    readonly property real switcherOrbitMiddle: 0.458
    readonly property real switcherOrbitTitle: 0.71
    readonly property real switcherOrbitDepth: 0.16
    readonly property real switcherMoonsFull: 0.7
    readonly property real switcherOrbitLine: 1.5
    readonly property real switcherOrbitLineAlpha: 0.2
    readonly property real switcherMoonShade: 0.28
    readonly property real switcherMinimizedShade: 0.62
    readonly property real switcherMoonIconBelow: 0.35
    readonly property int switcherTileHeight: 210
    readonly property int switcherTileLeast: 140
    readonly property int switcherTileShrinkPx: 4
    readonly property real switcherTileNarrow: 0.95
    readonly property real switcherTileWide: 1.5
    readonly property real switcherPanelShare: 0.86
    readonly property int switcherTitleIcon: 32
    readonly property int switcherTileIcon: 20
    readonly property real lockTravelMm: 36
    readonly property int lockHandOverMs: 30000
    readonly property real lockFlickMmS: 100
    readonly property real lockCommitAt: 0.5
    readonly property real lockStretch: 0.06
    readonly property real lockDateFrom: 0.6
    readonly property real lockLineFrom: 0.68
    readonly property real lockMusicFrom: 0.76
    readonly property real lockClockShare: 0.293
    readonly property real lockClockMiddle: 0.418
    readonly property real lockDateTop: 0.238
    readonly property real lockDateShare: 0.0196
    readonly property real lockNameTop: 0.576
    readonly property real lockNameShare: 0.0225
    readonly property real lockNameWidest: 0.5
    readonly property real lockLineTop: 0.6
    readonly property real lockLineUnderName: 0.618
    readonly property real lockLineShare: 0.0142
    readonly property real lockLineWidest: 0.6
    readonly property real lockOwnTop: 0.034
    readonly property real lockOwnShare: 0.0169
    readonly property real lockFieldMiddle: 0.668
    readonly property real lockDotShare: 0.0116
    readonly property real lockFailureTop: 0.7
    readonly property real lockFailureShare: 0.0169
    readonly property real lockRiseShare: 0.0124
    readonly property real lockMark: 0.0319
    readonly property real lockPeopleShare: 0.0145
    readonly property real lockPeopleBottom: 0.04
    readonly property real lockPeopleWidest: 0.8
    readonly property real lockPeopleAboveMusic: 0.02
    readonly property real lockOpeningTop: 0.34
    readonly property real lockOpeningFace: 0.17
    readonly property real lockOpeningGap: 0.022
    readonly property real lockOpeningName: 0.034
    readonly property real lockOpeningNoteGap: 0.008
    readonly property real lockOpeningNote: 0.0196
    readonly property int lockOpeningNoteMs: 150
    readonly property int lockCornerInset: 24
    readonly property int lockPreviewHeight: textSized(236)
    readonly property int lockPreviewClock: textSized(72)

    readonly property string glyphFingerprint: "\u{F0237}"
    readonly property int printEnrol: 164
    readonly property int printInvite: 104
    readonly property int printRowMark: 18
    readonly property int sheetMark: 44
    readonly property real printInRing: 0.66
    readonly property real ridgeAlpha: 0.2
    readonly property real printRingLine: 0.022
    readonly property real printCheckShare: 0.46
    readonly property real printGone: 0.84
    readonly property real printCheckFrom: 0.6
    readonly property real printKick: 1.9
    readonly property real ringSegmentFrom: 0.6
    readonly property real ringGapMost: 9
    readonly property real ringGapsShare: 140
    readonly property real ringEdgeShare: 0.6
    readonly property real printStepShare: 0.13
    readonly property real markFrom: 0.9
    readonly property real markReadingScale: 0.88
    readonly property real markPopRoom: 1.1
    readonly property real markRestAlpha: glyphAlpha
    readonly property int stageAbove: emptyAbove
    readonly property int stageTextAbove: 28
    readonly property int stageActionsAbove: 22
    readonly property int stageTextWidth: 400
    readonly property int fingerprintNameMost: 40

    readonly property int settingsWidth: 1180
    readonly property int pickListHeight: 320
    readonly property int shortPickListHeight: 180
    readonly property int inRowPickListHeight: 236
    readonly property size worldMapDots: Qt.size(144, 58)
    readonly property real worldMapAspect: 144 / 62
    readonly property int worldMapNorth: 80
    readonly property int worldMapSouth: -58
    readonly property int worldMapLandNorth: 78
    readonly property int worldMapLandSouth: -56
    readonly property real worldMapDotRadius: 0.36
    readonly property real worldMapDayWarmth: 0.35
    readonly property real worldMapNightAlpha: 0.2
    readonly property real worldMapNearDegrees: 7
    readonly property real worldMapGroundAlpha: 0.4
    readonly property real worldMapRimAlpha: 0.85
    readonly property int mapPin: 13
    readonly property int mapPointedPin: 10
    readonly property int mapPinRim: 3
    readonly property int mapTagGap: 6
    readonly property int turnedClockText: textSized(46)
    readonly property int turnedClockDragStep: 14
    readonly property int turnedClockWheelStep: 40
    readonly property int turnedClockStepRoom: 20
    readonly property int settingsHeight: 860
    readonly property size settingsMin: Qt.size(900, 520)
    readonly property real settingsMostOfOutput: 0.9
    readonly property int explorerWidth: 1080
    readonly property int explorerHeight: 720
    readonly property int explorerCompareWidth: 620
    readonly property int explorerComparePicture: 36
    readonly property real explorerCompareMostOfWindow: 0.6
    readonly property int explorerRenameWidth: 640
    readonly property int explorerRenameLabel: 88
    readonly property int explorerRenamePreview: 240
    readonly property real explorerRenameMostOfWindow: 0.4
    readonly property int explorerRenamePieceWidth: 300
    readonly property int renameSettleMs: 150
    readonly property int propertiesWidth: 440
    readonly property int propertiesHeight: 640
    readonly property int propertiesSeveralHeight: 300
    readonly property int propertiesPicture: 64
    readonly property int propertiesWhereFolders: 3
    readonly property int settingsSide: 236
    readonly property int settingsSideX: 12
    readonly property int settingsSideY: 12
    readonly property int settingsHero: 112
    readonly property int settingsHeroBelow: 14
    readonly property int settingsPaneX: 28
    readonly property int settingsPaneBottom: 28
    readonly property int storeWidth: 1280
    readonly property int storeHeight: 840
    readonly property int storeSide: 224
    readonly property int storePageX: 28
    readonly property int storePageTop: 24
    readonly property int storePageBottom: 80
    readonly property int storeTitleBelow: 18
    readonly property int storeSectionGap: 30
    readonly property int storeHeadingBelow: 10
    readonly property int storeEmptyPad: 40
    readonly property int storeAppX: 36
    readonly property int storeAppTop: 64
    readonly property int storePaneTop: 28
    readonly property int storeAppHeadGap: 24
    readonly property int storeAppBodyTop: 34
    readonly property int storeAppBottom: 90
    readonly property int storePartGap: 26
    readonly property int storeBackX: 14
    readonly property int pendingShownAfterMs: 300
    readonly property int flowCycleMs: 6000
    readonly property int flowStepMs: 33
    readonly property int schemeCardWidth: 128
    readonly property int promptInset: 10
    readonly property int promptRowPixels: 12
    readonly property int terminalPreviewHeight: 168
    readonly property var terminalPreviewText: ({
        "small": { pixels: 11, rows: 9 },
        "default": { pixels: 13, rows: 8 },
        "large": { pixels: 15, rows: 7 },
        "larger": { pixels: 17, rows: 6 }
    })
    readonly property int terminalBlinkMs: 600
    readonly property int chosenRing: 2
    readonly property int chosenRingGap: 3
    readonly property int swatch: 26
    readonly property int strengthSlider: 180
    readonly property real wallpaperAspect: 16 / 10
    readonly property real cameraAspect: 16 / 9
    readonly property int wallpaperThumbMin: 148
    readonly property int wallpaperGap: 8
    readonly property int wallpaperPage: 12
    readonly property int wallpaperSeenAhead: 240
    readonly property int fontSeenAhead: 240
    readonly property int pointerSeenAhead: 240
    readonly property int sliderRestMs: 100
    readonly property real faceLineHeight: 1.3
    readonly property int compareMaxHeight: 380
    readonly property int compareKnob: 28
    readonly property int compareLine: 2
    readonly property real recolourStrength: 0.85
    readonly property real pictureLabelAlpha: 0.55
    readonly property int pictureLabelInset: 10
    readonly property int shimmerMs: 1200
    readonly property int spinMs: 900
    readonly property int settingsCardPad: 12
    readonly property int settingsContentMax: 1240
    readonly property int readWidth: 720
    readonly property int activityInfoWidth: 320
    readonly property int roomyRow: 52
    readonly property int roomyRowRoom: 12
    readonly property int keycapGap: 3
    readonly property string glyphSuperKey: "\u{F033D}"
    readonly property string glyphAssistKey: "\u{F0674}"
    readonly property string glyphTrackpad: "\u{F07F8}"
    readonly property string glyphMouse: "\u{F037D}"
    readonly property var keycapGlyphs: ({ Super: glyphSuperKey, Copilot: glyphAssistKey, Touchpad: glyphTrackpad })
    readonly property int demoWidth: 400
    readonly property int demoHeight: 250
    readonly property int usageLineGap: 2
    readonly property int demoInputGap: 14
    readonly property int demoKeystrokeMs: 42
    readonly property int demoAnswerMs: 400
    readonly property int demoVeilMs: 260
    readonly property real demoEdgeAlpha: 0.24
    readonly property int demoBarHeight: 12
    readonly property int demoGapsOut: 6
    readonly property real demoLift: 0.04
    readonly property real demoShakeMost: 4
    readonly property real demoDent: 0.3
    readonly property real demoDentRadius: 24
    readonly property real demoDentShown: 0.002
    readonly property int explainerMark: 18
    readonly property int explainerGlyph: 15
    readonly property int explainerHoverMs: 150
    readonly property int explainerWidth: 320
    readonly property int explainerPad: 14
    readonly property int explainerGap: 6
    readonly property int explainerDemoHeight: 160
    readonly property int detailKeepMs: 1200
    readonly property int wallpaperReach: 600
    readonly property real strengthStep: 0.05
    readonly property int toastWidth: 360
    readonly property int previewBarRows: 5
    readonly property int previewFrameMargin: 24
    readonly property real previewShare: 0.4
    readonly property real effectsPreviewShare: 0.575
    readonly property int effectsControlsLeast: 320
    readonly property int choiceListMin: 120
    readonly property point wallpaperFeel: Feels.glide
    readonly property real wallpaperDarkestBrightness: 0.3
    readonly property real wallpaperBlurMostShare: 0.05
    readonly property real wallpaperBlurTexels: 9
    readonly property var hyprGaps: windowsTopic.data.spacing ?? ({})
    readonly property int hyprGapsIn: hyprGaps.inner ?? 3
    readonly property int hyprGapsOut: hyprGaps.outer ?? 8
    readonly property int hyprBorder: 2
    readonly property int hyprRounding: 5
    readonly property int deskWidth: 420
    readonly property real deskAspect: 0.536
    readonly property real deskBarShare: 0.07
    readonly property var deskGaps: ({ none: 0, compact: 0.012, roomy: 0.03 })
    readonly property var deskCorners: ({ sharp: 0, default: 4, rounder: 8 })
    readonly property real deskSplit: 0.55
    readonly property int deskScreenWidth: 560
    readonly property int deskPicksLeast: 340
    readonly property int saveBarRoom: 72
    readonly property int saveBarBelow: 18
    readonly property int saveBarLift: 24
    readonly property string glyphHeart: "\u{F02D1}"
    readonly property string glyphHeartOutline: "\u{F02D5}"
    readonly property real heartPopFrom: 0.82
    readonly property string glyphSound: "\u{F057E}"
    readonly property string glyphBell: "\u{F009A}"
    readonly property string glyphSoundLow: "\u{F057F}"
    readonly property string glyphSoundOff: "\u{F075F}"
    readonly property string glyphAlertStop: "\u{F0029}"
    readonly property string glyphTimer: "\u{F051B}"
    readonly property string glyphPlug: "\u{F06A5}"
    readonly property string glyphUnplug: "\u{F06A6}"
    readonly property string glyphBatteryAlert: "\u{F0083}"
    readonly property string glyphDone: "\u{F05E1}"
    readonly property string glyphBellRing: "\u{F009E}"
    readonly property string glyphLogin: "\u{F0342}"
    readonly property var soundGlyphs: ({
        "message": glyphBell, "message-new-instant": glyphInbox, "dialog-warning": glyphError,
        "dialog-error": glyphAlertStop, "phone-incoming-call": glyphVoiceCall,
        "alarm-clock-elapsed": glyphTimer, "audio-volume-change": glyphSound,
        "screen-capture": glyphScreenshot, "power-plug": glyphPlug, "power-unplug": glyphUnplug,
        "battery-low": glyphBatteryAlert, "device-added": glyphCable, "device-removed": glyphEject,
        "complete": glyphDone, "bell": glyphBellRing, "desktop-login": glyphLogin,
        "x-mars-key": glyphKeyboard, "x-mars-click": glyphMouse
    })
    readonly property int soundTileWidth: 130
    readonly property int soundTileBadge: 34
    readonly property string glyphPaused: "\u{F0F65}"
    readonly property string glyphHuddle: "\u{F02CB}"
    readonly property int statusEmoji: 13
    readonly property int pickedEmoji: 16
    readonly property int statusTextMost: 100
    readonly property int mePopoverWidth: 440
    readonly property int pauseMorningHour: 9
    readonly property int pauseNightEndHour: 5
    readonly property int reorderHandle: 24
    readonly property string glyphChannel: "\u{F0423}"
    readonly property string glyphLocked: "\u{F033E}"
    readonly property string glyphKey: "\u{F0306}"
    readonly property string glyphAdmin: "\u{F099D}"
    readonly property string glyphSchedule: "\u{F0150}"
    readonly property string glyphPencil: "\u{F03EB}"
    readonly property string glyphTopic: glyphPencil
    readonly property string glyphInThread: "↳"
    readonly property int scheduleMorningHour: 9
    readonly property int scheduleStepMinutes: 15
    readonly property int scheduleLeadMinutes: 60
    readonly property int whenStepperWords: 96
    readonly property int mentionChannels: 20
    readonly property string glyphTranscript: "\u{F09A8}"

    readonly property string glyphArrangement: "\u{F0FB0}"
    readonly property string glyphCog: "\u{F08BB}"
    readonly property string glyphChoices: "\u{F054F}"
    readonly property string glyphPhones: "\u{F09A7}"
    readonly property string glyphPrinter: "\u{F042A}"
    readonly property string glyphPhone: "\u{F011C}"
    readonly property string glyphCheck: "\u{F012C}"
    readonly property string glyphExclamation: "\u{F0205}"
    readonly property int pairStage: 208
    readonly property int pairCopyGap: 6
    readonly property int pairedHoldMs: 1200
    readonly property int countdownTickMs: 1000
    readonly property int arrangementPicture: 300
    readonly property int arrangementSide: 24
    readonly property int arrangementPad: 16
    readonly property int arrangementHintBelow: 12
    readonly property int arrangementButtonsInset: 12
    readonly property real arrangementFitMost: 0.165
    readonly property real arrangementAir: 0.9
    readonly property int mirrorOffset: 8
    readonly property int arrangementTileGap: 8
    readonly property int tileNameLeast: 92
    readonly property int arrangementGrabLeast: 44
    readonly property int arrangementNameGap: 4
    readonly property real arrangementZoomMost: 6
    readonly property real arrangementWheelZoom: 1.2
    readonly property real arrangementWheelPan: 0.4
    readonly property int arrangementZoomTravel: 20
    readonly property int tilePicture: 320
    readonly property real tileLift: 0.035
    readonly property real chipLift: 0.06
    readonly property real chipSmallest: 0.4
    readonly property int outlineWidth: 1
    readonly property real tileDim: 0.4
    readonly property real deviceCornerShare: 0.1
    readonly property int deviceEdge: 1
    readonly property real deviceEdgeLight: 0.2
    readonly property int deviceHoleLeast: 3
    readonly property real deviceHoleAlpha: 0.85
    readonly property real foldBentAlpha: 0.32
    readonly property int deviceLabelPad: 6
    readonly property int devicePictureWidth: 72
    readonly property int devicePictureHeight: 46
    readonly property real deviceAspect: 9 / 19.5
    readonly property real deviceMarkCorner: 3.5
    readonly property real deviceMarkLine: 1.5
    readonly property real deviceMarkAlpha: 0.8
    readonly property int deviceHeadGap: 12
    readonly property int deviceLineGap: 3
    readonly property int deviceSectionGap: 26
    readonly property int deviceDropRoom: 6
    readonly property int deviceFactsAbove: 4
    readonly property int factGlyph: 16
    readonly property int factPadY: 5
    readonly property int factBarWidth: 120
    readonly property int factBarGap: 5
    readonly property real outOfReachAlpha: 0.55
    readonly property int lookRings: 3
    readonly property int lookRingMs: 1800
    readonly property int lookRingGapMs: 600
    readonly property int lookRingReach: 10
    readonly property real lookRingLine: 1.5
    readonly property real lookRingAlpha: 0.7
    readonly property real lookRingStillAlpha: 0.4
    readonly property int buzzSwings: 4
    readonly property real buzzTilt: 7
    readonly property int buzzStepMs: 45
    readonly property int buzzRestMs: 480
    readonly property int lookBadgeOut: 5
    readonly property int warmGap: 3
    readonly property int dropOpensMs: 600
    readonly property int dropRestMs: 500
    readonly property int dropCueMs: 300
    readonly property real dropCueAlpha: 0.25
    readonly property int dropTremble: 6
    readonly property real dropTint: 0.10
    readonly property real dropTintHot: 0.20
    readonly property real dropEdgeAlpha: 0.55
    readonly property real dropEdge: 1.5
    readonly property int dropPillPadX: 12
    readonly property int dropPillPadY: 6
    readonly property int deviceTileGlyph: 20
    readonly property int batteryMarkWidth: 20
    readonly property int batteryMarkHeight: 11
    readonly property int batteryMarkNub: 2
    readonly property int batteryFillLeast: 3
    readonly property int batteryBolt: 9
    readonly property real stackedFront: 0.7
    readonly property real stackedGap: 1.5
    readonly property int progressRingLine: 2
    readonly property int barRing: 21
    readonly property int barRingSize: barSized(barRing)
    readonly property real ringedShrink: 0.78
    readonly property real finishedPop: 0.72
    readonly property int transferBar: 3
    readonly property int transferListMax: 250
    readonly property int progressLine: 2
    readonly property int arrivingLineMost: 140
    readonly property real arrivingCellLine: 0.7
    readonly property int placeRing: 16
    readonly property int progressButtonRing: 22
    readonly property real progressButtonPop: 0.6
    readonly property real progressButtonSpin: 0.28
    readonly property int storePageWidth: 960
    readonly property int storeGap: 16
    readonly property int storeRowPad: 8
    readonly property int storeLockupGap: 12
    readonly property int storeRowIcon: 44
    readonly property int storeShotGap: 12
    readonly property int storeShotDecodeHeight: 336
    readonly property int storeFactX: 14
    readonly property int storeVersionX: 12
    readonly property int storeRowLeast: 320
    readonly property real storeResultsShare: 0.42
    readonly property int storeResultsLeast: 300
    readonly property int storePaneLeast: 420
    readonly property int storeSideColumn: 280
    readonly property int storeTwoColumnsFrom: 820
    readonly property int storeScriptWidth: 720
    readonly property int storeSheetScroll: 320
    readonly property int jobDetailsWidth: 340
    readonly property string glyphTablet: "\u{F04F6}"
    readonly property string glyphTabletOutline: "\u{F04F7}"
    readonly property string glyphCable: "\u{F0553}"
    readonly property string glyphSameNetwork: "\u{F05A9}"
    readonly property string glyphDirectLink: "\u{F0339}"
    readonly property string glyphStorage: "\u{F02CA}"
    readonly property string glyphThermometer: "\u{F050F}"
    readonly property string glyphLastSeen: "\u{F0150}"
    readonly property string glyphExtend: "\u{F0379}"
    readonly property string glyphBolt: "\u{F140B}"
    readonly property string glyphFile: "\u{F0214}"
    readonly property string glyphMusic: "\u{F075A}"
    readonly property string glyphQr: "\u{F0432}"
    readonly property string glyphEarth: "\u{F059F}"
    readonly property string glyphLanguage: "\u{F113D}"
    readonly property string glyphTranslate: "\u{F05CA}"
    readonly property string glyphSettings: "\u{F0493}"
    readonly property string glyphProfileSaver: "\u{F032A}"
    readonly property string glyphPower: "\u{F0425}"
    readonly property string glyphProfileFast: "\u{F04C5}"
    readonly property string glyphWifi: "\u{F0928}"
    readonly property string glyphBluetooth: "\u{F00AF}"
    readonly property string glyphLens: "\u{F0977}"
    readonly property string glyphSave: "\u{F0193}"
    readonly property string glyphBarLogo: "\u{100000}"
    readonly property string glyphBar: "\u{F1513}"
    readonly property string glyphCpu: "\u{F035B}"
    readonly property string glyphChip: "\u{F061A}"
    readonly property string glyphBattery: "\u{F0079}"
    readonly property string glyphRecord: "\u{F044A}"
    readonly property string glyphInfo: "\u{F02FD}"
    readonly property string glyphBluetoothOff: "\u{F00B2}"
    readonly property string glyphEarbuds: "\u{F1852}"
    readonly property string glyphHearingOff: "\u{F0A45}"
    readonly property string glyphHearing: "\u{F07C5}"
    readonly property string glyphAutoFix: "\u{F0068}"
    readonly property string glyphSpeaking: "\u{F05CB}"
    readonly property string glyphEqualizer: "\u{F0EA3}"
    readonly property string glyphTapHold: "\u{F0D77}"
    readonly property string glyphBellRingOutline: "\u{F009F}"
    readonly property string glyphBlock: "\u{F073A}"
    readonly property string glyphLeave: "\u{F0206}"
    readonly property string glyphDisappearing: "\u{F13AB}"
    readonly property string glyphLink: "\u{F0337}"
    readonly property string glyphEmail: "\u{F01EE}"
    readonly property string glyphGoogle: "\u{F02AD}"
    readonly property string glyphCalendar: "\u{F00F1}"
    readonly property string glyphToday: "\u{F00F6}"
    readonly property string glyphInstalled: "\u{F0120}"
    readonly property string glyphOffline: "\u{F05AA}"
    readonly property string glyphMoon: "\u{F0594}"
    readonly property string glyphCoffee: "\u{F0176}"
    readonly property string glyphRecent: "\u{F0109}"
    readonly property string glyphEmoji: "\u{F0570}"
    readonly property string glyphLogout: "\u{F0343}"
    readonly property string glyphSleep: "\u{F0904}"
    readonly property string glyphRestart: "\u{F0709}"
    readonly property string glyphAudio: "\u{F0387}"
    readonly property string glyphContact: "\u{F0004}"
    readonly property string glyphPdf: "\u{F0226}"
    readonly property string glyphSheet: "\u{F021B}"
    readonly property string glyphSlides: "\u{F0227}"
    readonly property string glyphSticker: "\u{F0785}"
    readonly property string glyphLocation: "\u{F034E}"
    readonly property string glyphDeleted: "\u{F073A}"
    readonly property string glyphHidden: "\u{F0209}"
    readonly property string glyphDocument: "\u{F0219}"
    readonly property string glyphZip: "\u{F05C4}"
    readonly property string glyphPoll: "\u{F0756}"
    readonly property string glyphDelivered: "\u{F012D}"
    readonly property string glyphBranch: "\u{F062C}"
    readonly property string glyphExtensions: "\u{F0431}"
    readonly property string glyphPointer: "\u{F01C0}"
    readonly property string glyphGitHub: "\u{F02A4}"
    readonly property string glyphUpdated: "\u{F04E6}"
    readonly property string glyphSoundMute: "\u{F0581}"
    readonly property string glyphBrightness: "\u{F00DE}"
    readonly property string glyphTouchpadOff: "\u{F0933}"
    readonly property string glyphSkipNext: "\u{F04AD}"
    readonly property string glyphSkipPrevious: "\u{F04AE}"
    readonly property string glyphClipboard: "\u{F0A38}"
    readonly property string glyphNightLight: "\u{F059A}"
    readonly property string glyphScreenshot: "\u{F0E51}"
    readonly property string glyphFolder: "\u{F024B}"
    readonly property string glyphTrackPrevious: "\u{F045F}"
    readonly property string glyphTrackNext: "\u{F0211}"
    readonly property string glyphLyrics: "\u{F1022}"
    readonly property string glyphMusicWallpaper: "\u{F0E09}"
    readonly property string glyphHotspot: "\u{F0003}"
    readonly property string glyphVpnOff: "\u{F0499}"
    readonly property string glyphEthernet: "\u{F0200}"
    readonly property string glyphFirewall: "\u{F1A11}"
    readonly property string glyphSecureBoot: "\u{F0999}"
    readonly property string glyphWaiting: "\u{F0780}"
    readonly property string glyphRefresh: "\u{F0450}"
    readonly property real barStripAlpha: 0.78
    readonly property int barStripLeast: 3
    readonly property int barStripGrab: 14
    readonly property int barGhostWidth: 120
    readonly property int barGhostHeight: 7
    readonly property int sizeScreen: 104
    readonly property int sizeScreenGap: 14
    readonly property int windowDialogWidth: 480
    readonly property int updateHistoryWidth: 560
    readonly property int updateHistoryListMost: 400
    readonly property int padKeyLeast: 44
    readonly property int padKeyInset: 4
    readonly property int padKeyText: textSized(20)
    readonly property int padKeyEqualsText: textSized(24)
    readonly property int padKeySecondText: textSized(10)
    readonly property int padKeySecondGap: 2
    readonly property real padKeyFill: 0.05
    readonly property real padKeyFillHover: 0.13
    readonly property real padKeyDigitFill: 0.10
    readonly property real padKeyDigitFillHover: 0.16
    readonly property real padKeyFillPressed: 0.20
    readonly property real padKeyLockedFill: 0.22
    readonly property real padKeyEqualsHover: 1.06
    readonly property int calculatorWidth: 435
    readonly property int calculatorHeight: 675
    readonly property int calculatorLeastWidth: 300
    readonly property int calculatorLeastHeight: 440
    readonly property int calculatorDisplayX: 18
    readonly property int calculatorDisplayTop: 6
    readonly property int calculatorDisplayBottom: 8
    readonly property int calculatorChipsHeight: textSized(24)
    readonly property int calculatorEchoHeight: textSized(26)
    readonly property int calculatorFunctionRow: 34
    readonly property int calculatorBlockGap: 12
    readonly property real calculatorSideFunctionShare: 1.25 / 2.25
    readonly property real calculatorBoardGroupShare: 1.2 / 2.05
    readonly property real calculatorHistoryShare: 0.34
    readonly property int calculatorHistoryMost: 320
    readonly property int calculatorGroupLeast: 190
    readonly property int calculatorGroupGap: 14
    readonly property int calculatorHistoryPopWidth: 280
    readonly property int calculatorHistoryPopMost: 340
    readonly property int calculatorBrowseWidth: 420
    readonly property int calculatorBrowseListMost: 380
    readonly property real calculatorBrowseListShare: 0.5
    readonly property int calculatorBrowseMargin: 48
    readonly property int calculatorVariableHeight: textSized(28)
    readonly property int calculatorVariablePadX: 9
    readonly property int calculatorVariableGap: 6
    readonly property int calculatorVariableValueMost: 140
    readonly property int calculatorStripBottom: 8
    readonly property int calculatorMatrixDot: 4
    readonly property int calculatorMatrixDotGap: 1
    readonly property int calculatorMatrixDotsMost: 4
    readonly property real calculatorMatrixDotAlpha: 0.45
    readonly property real calculatorBracketWidth: 1.5
    readonly property int calculatorBracketTick: 4
    readonly property int calculatorMatrixColumnGap: 10
    readonly property int calculatorMatrixCell: 56
    readonly property int calculatorMatrixCellGap: 4
    readonly property int calculatorLetterSize: textSized(28)
    readonly property int calculatorLettersPerRow: 7
    readonly property int calculatorLetterGap: 3
    readonly property int calculatorTakenDot: 3
    readonly property real shakeKickText: 260
    readonly property int welcomeWidth: 720
    readonly property int welcomeHeight: 540
    readonly property int welcomeInset: 32
    readonly property int welcomeHelloAbove: 56
    readonly property int welcomeTitleAbove: 24
    readonly property int welcomeHeroAbove: 56
    readonly property real welcomeHeroAspect: 2.4
    readonly property int welcomeHeroTitleAbove: 22
    readonly property int welcomeLineAbove: 8
    readonly property int welcomeLineWidth: 560
    readonly property int welcomeHelloLineWidth: 400
    readonly property int welcomeActionsAbove: 20
    readonly property int welcomeListAbove: 16
    readonly property int welcomeFactWidth: 240
    readonly property int welcomeFactBelow: 16
    readonly property int welcomeCardGap: 10
    readonly property int welcomeAppIcon: 32
    readonly property real welcomePictureShare: 0.56
    readonly property int welcomePictureMost: 760
    readonly property real welcomePictureAspect: 960 / 634
    readonly property int stepFooterHeight: 54
    readonly property int installerBodyBelow: 16
    readonly property int installerPickShown: 6
    readonly property int installerQrSize: 112
    readonly property int installerKeyTile: 120
    readonly property real installerDiskStepBytes: 8e9
    readonly property real installerDiskPageBytes: 64e9
    readonly property int installerStrengthSteps: 4
    readonly property int installerStrengthBar: 4
    readonly property int installerStrengthWords: 64
    readonly property int installerStrengthDebounceMs: 150
    readonly property int installerNamesDebounceMs: 150
    readonly property int installerWifiRowsShown: 5
    readonly property int installerLostShown: 3
    readonly property int installerErrorLinesShown: 4
    readonly property int installerReportQrSize: 316
    readonly property int installerUndoShown: 4
    readonly property int installerCopilotBurstMs: 50
    readonly property int installerCopilotHoldMs: 30
    readonly property int installerCopilotRecord: 1
    readonly property int xkbKeycodeOffset: 8
    readonly property int copilotTriggerCode: 193
    readonly property list<int> keyboardModifierCodes: [29, 42, 54, 56, 97, 100, 125, 126]
    readonly property list<string> glyphWifiBars: ["\u{F092F}", "\u{F091F}", "\u{F0922}", "\u{F0925}", "\u{F0928}"]
    readonly property int pageDot: 6
    readonly property int pageDotSlot: 14
    readonly property int pageDotHeight: 22
    readonly property int pageDotCurrent: 16
    readonly property real pageDotAlpha: 0.22
    readonly property real pageDotHoverAlpha: 0.45
    readonly property int pageDotLeastGap: 1
    readonly property int pageDotLeastSlot: 9
    readonly property int planetTurnMs: 150000
    readonly property real planetDomeShare: 0.62
    readonly property vector3d planetSun: Qt.vector3d(-0.9, 0.4, 0.12)
    readonly property real planetBump: 0.7
    readonly property real planetSoft: 1
    readonly property real planetFastestTurn: 5
    readonly property int planetSpeedMs: 80
    readonly property real planetFacing: 4.2

    readonly property bool reducedMotion: Motion.reduced
    readonly property real elasticResist: 0.55

    function unit(x: real): real { return Math.min(1, Math.max(0, x)) }

    function isGlyph(label: string): bool {
        const first = label.codePointAt(0) ?? 0
        return (first >= privateUseFirst && first <= privateUseLast) || first >= privateUsePlanesFirst
    }

    function glyphFamily(label: string): string {
        return (label.codePointAt(0) ?? 0) >= marsIconsFirst ? fontMarsIcons : fontGlyph
    }

    function fileUrl(path: var): url {
        return Shell.fileUrl(path ?? "")
    }

    function wallpaperUrl(wallpaper: var): url {
        if ((wallpaper.file ?? "") !== "")
            return fileUrl(wallpaper.file)
        const link = StandardPaths.writableLocation(StandardPaths.ConfigLocation) + "/mars/theme/wallpaper"
        return `${link}?${encodeURIComponent(wallpaper.origin ?? "")}&${wallpaper.bytes ?? 0}&${wallpaper.strength ?? 0}`
    }

    function depthMapUrl(wallpaper: var): url {
        return wallpaper.depth?.verdict === "ready" ? fileUrl(wallpaper.depth.file) : ""
    }

    function halfPixel(length: real): real {
        return Math.round(length * 2) / 2
    }

    function controlCorner(height: real): real {
        return halfPixel(height * (corners.control ?? 0) / controlReference)
    }

    function smallCorner(height: real): real {
        return halfPixel(height * (corners.small ?? 0) / smallReference)
    }

    function pillCorner(height: real): real {
        return sharpCorners ? smallCorner(height) : height / 2
    }

    function heldCorner(corner: real, atDefault: real, side: real): real {
        return PillLimit.active ? PillLimit.held(corner, atDefault, side) : corner
    }

    function textSized(base: real): int {
        return Math.round(base * textScale)
    }

    function zoomedText(size: real, zoom: real): int {
        return Math.round(Math.max(size * zoom, Math.min(size, textLeast)))
    }

    function barSized(base: real): int {
        return Math.round(base * barScale)
    }

    function appliedFont(applied: var, face: FontLoader, installed: string): string {
        if (!applied)
            return installed
        return face.status === FontLoader.Ready ? face.name : applied.family
    }

    function keycapGlyph(cap: string): string {
        if (cap.endsWith(" fingers"))
            return glyphTrackpad
        if (cap.endsWith(" drag"))
            return glyphMouse
        return keycapGlyphs[cap] ?? ""
    }

    function tone(name: string, quiet: color): color {
        return name === "on" ? Theme.accent : name === "attention" ? Theme.orange : name === "danger" ? Theme.red : quiet
    }
    function batteryTone(low: bool, critical: bool): color {
        return critical ? Theme.red : low ? Theme.yellow : Theme.fg
    }

    function linkGlyph(link: string): string {
        return ({ cable: glyphCable, wifi: glyphSameNetwork, wifi_direct: glyphDirectLink, bluetooth: glyphBluetooth })[link] ?? ""
    }

    function fileGlyph(kind: string): string {
        return ({ folder: glyphFolder, image: glyphFileImage, video: glyphFileVideo, audio: glyphFileAudio,
                  pdf: glyphPdf, document: glyphFileDocument, spreadsheet: glyphFileTable,
                  slides: glyphFileSlides, text: glyphFileText, code: glyphFileCode,
                  archive: glyphFileArchive })[kind] ?? glyphFileOutline
    }
    function folderGlyph(special: string): string {
        return ({ desktop: glyphDesktop, download: glyphFolderDownload, templates: glyphFolderFile,
                  publicshare: glyphFolderAccount, documents: glyphFolderText, music: glyphFolderMusic,
                  pictures: glyphFolderImage, videos: glyphFolderPlay, projects: glyphFolderWrench })[special]
               ?? glyphFolder
    }
    readonly property var callKinds: ({ in: [glyphCallIn, "Incoming"], out: [glyphCallOut, "Outgoing"],
                                        missed: [glyphCallMissed, "Missed"], rejected: [glyphCallDeclined, "Declined"],
                                        blocked: [glyphBlock, "Blocked"], voicemail: [glyphVoicemail, "Voicemail"] })
    function callKindGlyph(kind: string): string {
        return callKinds[kind]?.[0] ?? glyphVoiceCall
    }
    function callKindWord(kind: string): string {
        return callKinds[kind]?.[1] ?? ""
    }
    function placeGlyph(name: string): string {
        return ({ recent: glyphClock, home: glyphHome, desktop: glyphDesktop, documents: glyphFileDocument,
                  downloads: glyphDownloads, music: glyphMusic, pictures: glyphPictures, videos: glyphVideos,
                  drive: glyphDrive, network: glyphNetworkFolder, phone: glyphPhone, trash: glyphDelete,
                  archive: glyphFileArchive, connect: glyphPlus })[name]
               ?? glyphFolderOutline
    }

    function resisted(past: real, reach: real): real {
        return Math.sign(past) * reach * (1 - 1 / (Math.abs(past) * elasticResist / reach + 1))
    }
    function unresisted(shown: real, reach: real, mostShare: real): real {
        const share = Math.min(Math.abs(shown) / reach, mostShare)
        return Math.sign(shown) * (1 / (1 - share) - 1) * reach / elasticResist
    }
}
