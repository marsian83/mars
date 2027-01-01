cmake_minimum_required(VERSION 3.21)
project(mars-noteswipe-check LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

find_package(Qt6 6.12 REQUIRED COMPONENTS Core Qml Quick Test)
qt_standard_project_setup(REQUIRES 6.12)

set(ui ${CMAKE_CURRENT_SOURCE_DIR}/../..)
set(motion ${ui}/src/motion)
foreach(path notifications/NoteCard design/drag/Swipe design/drag/SwipeHold design/motion/CardFollows)
    set(file ${ui}/qml/${path}.qml)
    get_filename_component(name ${file} NAME)
    set_source_files_properties(${file} PROPERTIES QT_RESOURCE_ALIAS ${name})
    list(APPEND files ${file})
endforeach()
set(stand_ins AppIcon.qml Button.qml Clock.qml Format.qml Glass.qml Glyph.qml IconTheme.qml Launch.qml NoteActions.qml
    ReplyDrafts.qml RoundImage.qml Scene.qml ThemeIcon.qml Theme.qml Tint.qml Tokens.qml Txt.qml)
set_source_files_properties(${ui}/qml/design/drag/SwipeHold.qml Clock.qml Format.qml IconTheme.qml Launch.qml Theme.qml Tokens.qml
    PROPERTIES QT_QML_SINGLETON_TYPE TRUE)

qt_add_executable(mars-noteswipe-check noteswipecheck.cpp
    ${motion}/motion.h ${motion}/motion.cpp
    ${motion}/spring.h ${motion}/spring.cpp
    ${motion}/frameclock.cpp ${motion}/frameticker.cpp ${motion}/feels.cpp
    ${motion}/springmath.cpp
    ${ui}/src/design/coast.h ${ui}/src/design/coast.cpp
    ${ui}/src/design/barfaces.h ${ui}/src/design/barfaces.cpp)
qt_add_qml_module(mars-noteswipe-check
    URI Mars
    VERSION 1.0
    NO_CACHEGEN
    OUTPUT_DIRECTORY ${CMAKE_CURRENT_BINARY_DIR}/Mars
    QML_FILES ${files} ${stand_ins}
    SOURCES concentric.h
)
qt_add_resources(mars-noteswipe-check "feels" PREFIX "/" BASE ${ui} FILES ${ui}/feels.json)
target_include_directories(mars-noteswipe-check PRIVATE ${CMAKE_CURRENT_SOURCE_DIR} ${ui}/src ${motion} ${ui}/src/design)
target_compile_definitions(mars-noteswipe-check PRIVATE QT_NO_KEYWORDS)
target_link_libraries(mars-noteswipe-check PRIVATE Qt6::Core Qt6::Qml Qt6::Quick Qt6::Test)
