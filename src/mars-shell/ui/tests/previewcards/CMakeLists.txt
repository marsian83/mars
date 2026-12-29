cmake_minimum_required(VERSION 3.21)
project(mars-preview-cards-check LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

find_package(Qt6 6.12 REQUIRED COMPONENTS Core Qml Quick Test)
qt_standard_project_setup(REQUIRES 6.12)

set(ui ${CMAKE_CURRENT_SOURCE_DIR}/../..)
set(looked_at PreviewScreen PreviewSection)
set(stand_ins Appear.qml BackdropStandIn.qml BarFace.qml Clock.qml Core.qml DeskEditor.qml DeskInbox.qml DeskTerminal.qml
    DeskWindow.qml DockDrag.qml DockSlab.qml ListOrSegmented.qml MediaCard.qml NoteCard.qml PageTitle.qml PanelStandIn.qml
    SavedLook.qml ScreenPreview.qml Tokens.qml Topic.qml WallpaperPicture.qml WifiCard.qml)
foreach(name IN LISTS looked_at)
    set(file ${ui}/qml/settings/look/${name}.qml)
    set_source_files_properties(${file} PROPERTIES QT_RESOURCE_ALIAS ${name}.qml)
    list(APPEND files ${file})
endforeach()
set_source_files_properties(Clock.qml Core.qml Tokens.qml PROPERTIES QT_QML_SINGLETON_TYPE TRUE)

qt_add_executable(mars-preview-cards-check previewcardscheck.cpp)
qt_add_qml_module(mars-preview-cards-check
    URI Mars
    VERSION 1.0
    NO_CACHEGEN
    OUTPUT_DIRECTORY ${CMAKE_CURRENT_BINARY_DIR}/Mars
    QML_FILES ${files} ${stand_ins}
)
target_compile_definitions(mars-preview-cards-check PRIVATE QT_NO_KEYWORDS)
target_link_libraries(mars-preview-cards-check PRIVATE Qt6::Core Qt6::Qml Qt6::Quick Qt6::Test)
