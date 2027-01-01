cmake_minimum_required(VERSION 3.21)
project(mars-emoji-table-check LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

find_package(Qt6 6.12 REQUIRED COMPONENTS Core Network Qml Test)
qt_standard_project_setup(REQUIRES 6.12)

set(ui ${CMAKE_CURRENT_SOURCE_DIR}/../..)
set(looked_at ${ui}/qml/emoji/EmojiLayout.qml ${ui}/qml/emoji/EmojiTable.qml)
foreach(file IN LISTS looked_at)
    get_filename_component(name ${file} NAME)
    set_source_files_properties(${file} PROPERTIES QT_RESOURCE_ALIAS ${name})
endforeach()

qt_add_executable(mars-emoji-table-check emojitablecheck.cpp
    ${ui}/src/core/patch.h ${ui}/src/core/patch.cpp
    ${ui}/src/core/rowmodel.h ${ui}/src/core/rowmodel.cpp)
qt_add_qml_module(mars-emoji-table-check
    URI Mars
    VERSION 1.0
    NO_CACHEGEN
    OUTPUT_DIRECTORY ${CMAKE_CURRENT_BINARY_DIR}/Mars
    QML_FILES ${looked_at} Emoji.qml Topic.qml
)
target_include_directories(mars-emoji-table-check PRIVATE ${ui}/src ${ui}/src/core)
target_compile_definitions(mars-emoji-table-check PRIVATE QT_NO_KEYWORDS)
target_link_libraries(mars-emoji-table-check PRIVATE Qt6::Core Qt6::Network Qt6::Qml Qt6::Test)
