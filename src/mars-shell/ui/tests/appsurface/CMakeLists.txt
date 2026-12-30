cmake_minimum_required(VERSION 3.21)
project(mars-app-surface-check LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

find_package(Qt6 6.12 REQUIRED COMPONENTS Core Gui GuiPrivate Qml Quick QuickPrivate Test WaylandClientPrivate)
qt_standard_project_setup(REQUIRES 6.12)

set(ui ${CMAKE_CURRENT_SOURCE_DIR}/../..)
set(shell ${ui}/src/shell)
set(motion ${ui}/src/motion)
set(beside_stand_ins ${CMAKE_CURRENT_BINARY_DIR}/host)
foreach(file IN ITEMS ${shell}/appsurface.h ${shell}/appsurface.cpp standins/backgroundeffect.h standins/launch.h
        standins/shell.h)
    get_filename_component(name ${file} NAME)
    configure_file(${file} ${beside_stand_ins}/${name} COPYONLY)
endforeach()

qt_add_executable(mars-app-surface-check appsurfacecheck.cpp)
qt_add_qml_module(mars-app-surface-check
    URI Mars
    VERSION 1.0
    NO_CACHEGEN
    OUTPUT_DIRECTORY ${CMAKE_CURRENT_BINARY_DIR}/Mars
    SOURCES
        ${beside_stand_ins}/appsurface.h ${beside_stand_ins}/appsurface.cpp
        ${shell}/surfaceitems.h ${shell}/surfaceitems.cpp
        ${shell}/movablewindow.h ${shell}/movablewindow.cpp
        ${motion}/motion.h ${motion}/motion.cpp
        ${motion}/spring.h ${motion}/spring.cpp
        ${motion}/frameclock.cpp ${motion}/frameticker.cpp ${motion}/feels.cpp ${motion}/springmath.cpp
    QML_FILES Surface.qml
)
qt_add_resources(mars-app-surface-check "feels" PREFIX "/" BASE ${ui} FILES ${ui}/feels.json)
target_include_directories(mars-app-surface-check PRIVATE ${beside_stand_ins} ${shell} ${motion} ${ui}/src)
target_compile_definitions(mars-app-surface-check PRIVATE QT_NO_KEYWORDS)
target_link_libraries(mars-app-surface-check PRIVATE Qt6::Core Qt6::GuiPrivate Qt6::Qml Qt6::Quick
    Qt6::QuickPrivate Qt6::Test Qt6::WaylandClientPrivate)
