cmake_minimum_required(VERSION 3.21)
project(mars-lock-check LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

find_package(Qt6 6.12 REQUIRED COMPONENTS Core Qml Quick Test)
qt_standard_project_setup(REQUIRES 6.12)

set(ui ${CMAKE_CURRENT_SOURCE_DIR}/../..)
set(motion ${ui}/src/motion)
set(looked_at
    ${ui}/qml/lock/LockScreen.qml
    ${ui}/qml/lock/LockTold.qml
    ${ui}/qml/design/parts/lock/LockFace.qml
    ${ui}/qml/design/parts/lock/LockNotes.qml
    ${ui}/qml/design/motion/CoverPose.qml
    ${ui}/qml/design/motion/FlashWash.qml
    ${ui}/qml/design/motion/ScreenFlash.qml
    ${ui}/qml/notifications/FlashTold.qml)
set(stand_ins Blank.qml Clock.qml Core.qml Format.qml LayerSurface.qml LockSurface.qml Shell.qml Theme.qml
    Tokens.qml Topic.qml)
foreach(file IN LISTS looked_at)
    get_filename_component(name ${file} NAME)
    set_source_files_properties(${file} PROPERTIES QT_RESOURCE_ALIAS ${name})
endforeach()
set_source_files_properties(Clock.qml Core.qml Format.qml Shell.qml Theme.qml Tokens.qml
    PROPERTIES QT_QML_SINGLETON_TYPE TRUE)

qt_add_executable(mars-lock-check lockcheck.cpp
    ${motion}/motion.h ${motion}/motion.cpp
    ${motion}/spring.h ${motion}/spring.cpp
    ${motion}/frameclock.cpp ${motion}/frameticker.cpp ${motion}/feels.cpp
    ${motion}/springmath.cpp)
qt_add_qml_module(mars-lock-check
    URI Mars
    VERSION 1.0
    NO_CACHEGEN
    OUTPUT_DIRECTORY ${CMAKE_CURRENT_BINARY_DIR}/Mars
    QML_FILES ${looked_at} ${stand_ins}
)
qt_add_resources(mars-lock-check "feels" PREFIX "/" BASE ${ui} FILES ${ui}/feels.json)
target_include_directories(mars-lock-check PRIVATE ${ui}/src ${motion})
target_compile_definitions(mars-lock-check PRIVATE QT_NO_KEYWORDS)
target_link_libraries(mars-lock-check PRIVATE Qt6::Core Qt6::Qml Qt6::Quick Qt6::Test)
