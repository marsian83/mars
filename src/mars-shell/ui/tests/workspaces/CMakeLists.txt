cmake_minimum_required(VERSION 3.21)
project(mars-workspaces-check LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

find_package(Qt6 6.12 REQUIRED COMPONENTS Core Network Qml Quick Test)
qt_standard_project_setup(REQUIRES 6.12)

set(ui ${CMAKE_CURRENT_SOURCE_DIR}/../..)
set(motion ${ui}/src/motion)
set(looked_at
    ${ui}/qml/bar/Workspaces.qml
    ${ui}/qml/design/motion/MarkHandover.qml
    ${ui}/qml/design/motion/PillEdges.qml)
set(stand_ins RoundedBox.qml Theme.qml Tokens.qml)
foreach(file IN LISTS looked_at)
    get_filename_component(name ${file} NAME)
    set_source_files_properties(${file} PROPERTIES QT_RESOURCE_ALIAS ${name})
endforeach()
set_source_files_properties(Theme.qml Tokens.qml PROPERTIES QT_QML_SINGLETON_TYPE TRUE)

qt_add_executable(mars-workspaces-check workspacescheck.cpp
    ${motion}/motion.h ${motion}/motion.cpp
    ${motion}/spring.h ${motion}/spring.cpp
    ${motion}/frameclock.cpp ${motion}/frameticker.cpp ${motion}/feels.cpp
    ${motion}/springmath.cpp
    ${ui}/src/core/patch.h ${ui}/src/core/patch.cpp
    ${ui}/src/core/rowmodel.h ${ui}/src/core/rowmodel.cpp
    ${ui}/src/design/pixelsnap.h ${ui}/src/design/pixelsnap.cpp)
qt_add_qml_module(mars-workspaces-check
    URI Mars
    VERSION 1.0
    OUTPUT_DIRECTORY ${CMAKE_CURRENT_BINARY_DIR}/Mars
    QML_FILES ${looked_at} ${stand_ins}
)
qt_add_resources(mars-workspaces-check "feels" PREFIX "/" BASE ${ui} FILES ${ui}/feels.json)
target_include_directories(mars-workspaces-check PRIVATE ${ui}/src ${motion} ${ui}/src/core ${ui}/src/design)
target_compile_definitions(mars-workspaces-check PRIVATE QT_NO_KEYWORDS)
target_link_libraries(mars-workspaces-check PRIVATE Qt6::Core Qt6::Network Qt6::Qml Qt6::Quick Qt6::Test)
