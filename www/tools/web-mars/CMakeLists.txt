cmake_minimum_required(VERSION 3.21)
project(mars-web LANGUAGES C CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)
if(NOT CMAKE_BUILD_TYPE)
    set(CMAKE_BUILD_TYPE Release)
endif()

set(STOW ${CMAKE_CURRENT_SOURCE_DIR}/../stow)

set(QT_NO_PRIVATE_MODULE_WARNING ON)
find_package(Qt6 6.12 REQUIRED COMPONENTS Core Gui GuiPrivate Qml Quick QuickPrivate ShaderTools Svg Network)
qt_standard_project_setup(REQUIRES 6.12)

qt_add_executable(mars-ui src/main.cpp shim/weblink.cpp shim/weblocalsocket.h)

set_source_files_properties(
    qml/Main.qml
    qml/settings/SettingsApp.qml
    qml/panels/explorer/ExplorerApp.qml
    qml/store/StoreApp.qml
    qml/calculator/CalculatorApp.qml
    PROPERTIES QT_QML_SINGLETON_TYPE FALSE)
set_source_files_properties(
    qml/design/base/Tokens.qml
    qml/design/base/Tip.qml
    qml/design/base/Format.qml
    qml/design/base/ListKeys.qml
    qml/design/base/EmojiAsk.qml
    qml/design/base/StorePlanning.qml
    qml/design/base/StoreShots.qml
    qml/design/motion/DepthHandoff.qml
    qml/design/surfaces/HungPanels.qml
    PROPERTIES QT_QML_SINGLETON_TYPE TRUE)

file(GLOB MARS_QML RELATIVE ${CMAKE_CURRENT_SOURCE_DIR} CONFIGURE_DEPENDS
     qml/*.qml qml/design/*/*.qml qml/design/parts/*/*.qml qml/design/parts/*/*.js qml/bar/*.qml qml/dev/*.qml
     qml/osd/*.qml qml/sound/*.qml qml/notifications/*.qml qml/calendar/*.qml qml/bluetooth/*.qml
     qml/emoji/*.qml qml/launcher/*.qml qml/power/*.qml qml/lock/*.qml qml/panels/*/*.qml
     qml/panels/*/*/*.qml qml/panels/*/*/*/*.qml qml/clipboard/*.qml qml/session/*.qml qml/polkit/*.qml qml/lens/*.qml qml/overview/*.qml qml/settings/*.qml qml/settings/*/*.qml qml/settings/*/*/*.qml qml/setup/*.qml qml/store/*.qml qml/wallpaper/*.qml qml/web/*.qml)

if(EXISTS ${CMAKE_CURRENT_SOURCE_DIR}/dead.txt)
    file(STRINGS ${CMAKE_CURRENT_SOURCE_DIR}/dead.txt MARS_DEAD_QML)
    list(REMOVE_ITEM MARS_QML ${MARS_DEAD_QML})
    set_property(DIRECTORY APPEND PROPERTY CMAKE_CONFIGURE_DEPENDS ${CMAKE_CURRENT_SOURCE_DIR}/dead.txt)
endif()

set(S src)
qt_add_qml_module(mars-ui
    URI Mars
    VERSION 1.0
    NO_LINT
    SOURCES
        ${S}/core/client.h ${S}/core/client.cpp
        ${S}/core/corehandle.h ${S}/core/corehandle.cpp
        ${S}/core/patch.h ${S}/core/patch.cpp
        ${S}/core/topic.h ${S}/core/topic.cpp
        ${S}/core/replylog.h ${S}/core/replylog.cpp
        ${S}/shell/shell.h ${S}/shell/shell.cpp
        ${S}/shell/webdesktop.h ${S}/shell/webdesktop.cpp
        ${S}/web/terminalview.h ${S}/web/terminalview.cpp
        ${S}/web/windowrim.h ${S}/web/windowrim.cpp
        ${S}/shell/enginesetup.h ${S}/shell/enginesetup.cpp
        ${S}/shell/hands.h ${S}/shell/hands.cpp
        ${S}/shell/measurementswitches.h ${S}/shell/measurementswitches.cpp
        ${S}/shell/surfaceitems.h ${S}/shell/surfaceitems.cpp
        ${S}/shell/layersurface.h ${S}/shell/layersurface.cpp
        ${S}/shell/blurarea.h ${S}/shell/blurarea.cpp
        ${S}/shell/backgroundeffect.h ${S}/shell/backgroundeffect.cpp
        ${S}/shell/fileoffer.h ${S}/shell/fileoffer.cpp
        ${S}/shell/keptclipboard.h ${S}/shell/keptclipboard.cpp
        ${S}/shell/keptselection.h ${S}/shell/keptselection.cpp
        ${S}/shell/keygrab.h ${S}/shell/keygrab.cpp
        ${S}/shell/pipewriter.h ${S}/shell/pipewriter.cpp
        ${S}/shell/launch.h ${S}/shell/launch.cpp
        ${S}/shell/appsurface.h ${S}/shell/appsurface.cpp
        ${S}/shell/desktopapplication.h ${S}/shell/desktopapplication.cpp
        ${S}/shell/calculatorupdate.h ${S}/shell/calculatorupdate.cpp
        ${S}/shell/calculatorstart.h ${S}/shell/calculatorstart.cpp
        ${S}/shell/frametiming.h ${S}/shell/frametiming.cpp
        ${S}/shell/framepacer.h ${S}/shell/framepacer.cpp
        ${S}/shell/sessionlock.h ${S}/shell/sessionlock.cpp
        ${S}/shell/locksurface.h ${S}/shell/locksurface.cpp
        ${S}/motion/spring.h ${S}/motion/spring.cpp
        ${S}/motion/springmath.h ${S}/motion/springmath.cpp
        ${S}/motion/throw.h ${S}/motion/throw.cpp
        ${S}/design/theme.h ${S}/design/theme.cpp
        ${S}/design/savedlook.h ${S}/design/savedlook.cpp
        ${S}/design/wallclock.h ${S}/design/wallclock.cpp
        ${S}/design/textzoom.h ${S}/design/textzoom.cpp
        ${S}/design/clawd.h ${S}/design/clawd.cpp
        ${S}/design/coffeecup.h ${S}/design/coffeecup.cpp
        ${S}/design/arc.h ${S}/design/arc.cpp
        ${S}/design/leveltrace.h ${S}/design/leveltrace.cpp
        ${S}/design/icons.h ${S}/design/icons.cpp
        ${S}/design/paletteimage.h ${S}/design/paletteimage.cpp
        ${S}/design/blurhashimage.h ${S}/design/blurhashimage.cpp
        ${S}/design/osdicon.h ${S}/design/osdicon.cpp
        ${S}/design/coast.h ${S}/design/coast.cpp
        ${S}/design/tipwindow.h ${S}/design/tipwindow.cpp
        ${S}/design/softstrip.h ${S}/design/softstrip.cpp
        ${S}/design/inkstroke.h ${S}/design/inkstroke.cpp
        ${S}/design/columnfit.h ${S}/design/columnfit.cpp
        ${S}/design/barlayout.h ${S}/design/barlayout.cpp
        ${S}/design/columnmath.h ${S}/design/columnmath.cpp
        ${S}/design/cornermath.h ${S}/design/cornermath.cpp
        ${S}/design/concentric.h ${S}/design/concentric.cpp
        ${S}/design/roundedbox.h ${S}/design/roundedbox.cpp
        ${S}/design/roundedboxborder.h ${S}/design/roundedboxborder.cpp
        ${S}/design/roundedboxmaterial.h ${S}/design/roundedboxmaterial.cpp
        ${S}/design/rowchoice.h ${S}/design/rowchoice.cpp
        ${S}/design/rowlines.h ${S}/design/rowlines.cpp
        ${S}/design/pixelsnap.h ${S}/design/pixelsnap.cpp
        ${S}/design/onscreen.h ${S}/design/onscreen.cpp
        ${S}/design/terminalpicture.h ${S}/design/terminalpicture.cpp
        ${S}/design/wholetextedit.h ${S}/design/wholetextedit.cpp
        ${S}/motion/zoom.h ${S}/motion/zoom.cpp
        ${S}/overview/dmabufplanes.h
        ${S}/overview/livecapture.h ${S}/overview/livecapture.cpp
        ${S}/overview/picturematerial.h ${S}/overview/picturematerial.cpp
        ${S}/overview/livepicture.h ${S}/overview/livepicture.cpp
        ${S}/overview/cardgrid.h ${S}/overview/cardgrid.cpp
        ${S}/overview/pinchstate.h ${S}/overview/pinchstate.cpp
        ${S}/video/camerawant.h ${S}/video/camerawant.cpp
        ${S}/video/videostream.h
        ${S}/video/videofeed.h ${S}/video/videofeed.cpp
        ${S}/arrangement/snapmath.h ${S}/arrangement/snapmath.cpp
        ${S}/arrangement/snap.h ${S}/arrangement/snap.cpp
    QML_FILES ${MARS_QML}
)

qt_add_resources(mars-ui "feels" PREFIX "/" FILES feels.json)
qt_add_resources(mars-ui "fonts" PREFIX "/" FILES fonts/NunitoBlack-Digits.ttf fonts/MarsIcons.ttf
    fonts/PromptSymbols-Regular.ttf fonts/PromptSymbols-Bold.ttf)
file(GLOB WEB_FONTS RELATIVE ${CMAKE_CURRENT_SOURCE_DIR} webfonts/*)
qt_add_resources(mars-ui "webfonts" PREFIX "/" FILES ${WEB_FONTS})

set(corners_file "${STOW}/theme/corners.toml")
file(STRINGS "${corners_file}" corner_power REGEX "^power = [0-9.]+$")
string(REGEX REPLACE "^power = " "" corner_power "${corner_power}")
set(corner_shape CORNER_POWER=${corner_power}.0 CORNER_CIRCLE_FROM=0.75)

file(GLOB SHADERS RELATIVE ${CMAKE_CURRENT_SOURCE_DIR} shaders/*.frag shaders/*.vert)
qt_add_shaders(mars-ui "shaders"
    PREFIX "/"
   
    GLSL "300es,100es"
    NOHLSL NOMSL
    BATCHABLE
    DEFINES ${corner_shape}
    FILES ${SHADERS}
)

target_include_directories(mars-ui BEFORE PRIVATE ${CMAKE_CURRENT_SOURCE_DIR}/shim)
target_include_directories(mars-ui PRIVATE ${S} ${S}/web ${S}/core ${S}/shell ${S}/motion ${S}/design ${S}/overview ${S}/video ${S}/arrangement)
target_include_directories(mars-ui PRIVATE ${STOW}/src/hypr/plugins/shared)
if(NOT MARS_AOT)
    set_target_properties(mars-ui PROPERTIES QT_QMLCACHEGEN_ARGUMENTS "--only-bytecode")
endif()
target_compile_definitions(mars-ui PRIVATE QT_NO_KEYWORDS)
set_source_files_properties(${S}/core/client.cpp PROPERTIES COMPILE_DEFINITIONS MARS_UI_BUILD="web")
set_source_files_properties(${S}/design/cornermath.cpp PROPERTIES COMPILE_DEFINITIONS "${corner_shape}")
target_link_libraries(mars-ui PRIVATE Qt6::Core Qt6::Gui Qt6::GuiPrivate Qt6::Qml Qt6::Quick Qt6::QuickPrivate Qt6::Svg Qt6::Network)
target_link_options(mars-ui PRIVATE -sINITIAL_MEMORY=128MB -sALLOW_MEMORY_GROWTH=1 -lembind -Oz)

file(GLOB MULTIMEDIA_STUB RELATIVE ${CMAKE_CURRENT_SOURCE_DIR} qmlstubs/QtMultimedia/*)
qt_add_resources(mars-ui "multimediastub" PREFIX "/qt/qml/QtMultimedia" BASE qmlstubs/QtMultimedia FILES ${MULTIMEDIA_STUB})

file(GLOB_RECURSE WEB_ICONS RELATIVE ${CMAKE_CURRENT_SOURCE_DIR} webicons/*)
qt_add_resources(mars-ui "webicons" PREFIX "/icons" BASE webicons FILES ${WEB_ICONS})
qt_import_plugins(mars-ui EXCLUDE Qt::QGifPlugin Qt::QICOPlugin Qt::QTlsBackendCertOnlyPlugin)
