cmake_minimum_required(VERSION 3.21)
project(mars-rowreveal-check LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

find_package(Qt6 6.12 REQUIRED COMPONENTS Core Qml Quick Test)
qt_standard_project_setup(REQUIRES 6.12)

set(ui ${CMAKE_CURRENT_SOURCE_DIR}/../..)
set(looked_at SettingsPage RowReveal RowFlash PageKeys KeysPlace ListKeys PickLists RowAround)
set(stand_ins Core.qml FadeEdges.qml Format.qml Group.qml Header.qml Launch.qml MenuOverlay.qml Page.qml Pages.qml
    PageTitle.qml QuietLine.qml RoundedBox.qml Scene.qml ScrollBox.qml SettingsRow.qml SettingsSubpage.qml
    Theme.qml Tokens.qml Topic.qml Txt.qml WindowDialog.qml)
foreach(name IN LISTS looked_at)
    file(GLOB_RECURSE file ${ui}/qml/design/${name}.qml)
    set_source_files_properties(${file} PROPERTIES QT_RESOURCE_ALIAS ${name}.qml)
    if(name MATCHES "^(ListKeys|PickLists|RowAround)$")
        set_source_files_properties(${file} PROPERTIES QT_QML_SINGLETON_TYPE TRUE)
    endif()
    list(APPEND files ${file})
endforeach()
set_source_files_properties(Core.qml Format.qml Launch.qml Theme.qml Tokens.qml PROPERTIES QT_QML_SINGLETON_TYPE TRUE)

qt_add_executable(mars-rowreveal-check rowrevealcheck.cpp)
qt_add_qml_module(mars-rowreveal-check
    URI Mars
    VERSION 1.0
    NO_CACHEGEN
    OUTPUT_DIRECTORY ${CMAKE_CURRENT_BINARY_DIR}/Mars
    QML_FILES ${files} ${stand_ins}
    SOURCES ${ui}/src/design/keydriven.h ${ui}/src/design/keydriven.cpp
)
target_include_directories(mars-rowreveal-check PRIVATE ${ui}/src/design)
target_compile_definitions(mars-rowreveal-check PRIVATE QT_NO_KEYWORDS)
target_link_libraries(mars-rowreveal-check PRIVATE Qt6::Core Qt6::Qml Qt6::Quick Qt6::Test)
