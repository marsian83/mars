cmake_minimum_required(VERSION 3.21)
project(mars-notecards-check LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

find_package(Qt6 6.12 REQUIRED COMPONENTS Core Qml Quick Test)
qt_standard_project_setup(REQUIRES 6.12)

set(ui ${CMAKE_CURRENT_SOURCE_DIR}/../..)
foreach(name Notifications NoteActions ReplyDrafts)
    set(file ${ui}/qml/notifications/${name}.qml)
    set_source_files_properties(${file} PROPERTIES QT_RESOURCE_ALIAS ${name}.qml)
    list(APPEND files ${file})
endforeach()
set(stand_ins Button.qml Core.qml DraftScene.qml EmptyState.qml Header.qml Launch.qml Made.qml Menu.qml NoteCard.qml
    NoteChoices.qml PanelCard.qml PauseAsk.qml PillButton.qml Popover.qml QuietLine.qml QuietNow.qml QuietTold.qml
    ReplyField.qml Scene.qml ScrollBox.qml Shortcuts.qml StateLine.qml TimedPill.qml Toasts.qml Tokens.qml Topic.qml
    Topics.qml Txt.qml)
set_source_files_properties(Core.qml Launch.qml Made.qml Tokens.qml Topics.qml PROPERTIES QT_QML_SINGLETON_TYPE TRUE)

qt_add_executable(mars-notecards-check notecardscheck.cpp)
qt_add_qml_module(mars-notecards-check
    URI Mars
    VERSION 1.0
    NO_CACHEGEN
    OUTPUT_DIRECTORY ${CMAKE_CURRENT_BINARY_DIR}/Mars
    QML_FILES ${files} ${stand_ins}
    SOURCES ${ui}/src/core/keyedrows.h ${ui}/src/core/keyedrows.cpp ${ui}/src/core/rowmodel.h
        ${ui}/src/core/rowmodel.cpp ${ui}/src/core/patch.h ${ui}/src/core/patch.cpp
)
target_include_directories(mars-notecards-check PRIVATE ${ui}/src/core)
target_compile_definitions(mars-notecards-check PRIVATE QT_NO_KEYWORDS)
target_link_libraries(mars-notecards-check PRIVATE Qt6::Core Qt6::Qml Qt6::Quick Qt6::Test)
