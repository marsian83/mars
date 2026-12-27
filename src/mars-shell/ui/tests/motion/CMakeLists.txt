cmake_minimum_required(VERSION 3.21)
project(mars-motion-check LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

find_package(Qt6 6.12 REQUIRED COMPONENTS Core Qml Quick Test)
qt_standard_project_setup(REQUIRES 6.12)

set(ui ${CMAKE_CURRENT_SOURCE_DIR}/../..)
set(motion ${ui}/src/motion)
qt_add_executable(mars-motion-check motioncheck.cpp
    ${motion}/motion.h ${motion}/motion.cpp
    ${motion}/spring.h ${motion}/spring.cpp
    ${motion}/frameclock.cpp ${motion}/frameticker.cpp ${motion}/feels.cpp
    ${motion}/springmath.cpp
    ${ui}/src/design/coast.h ${ui}/src/design/coast.cpp
    ${ui}/src/design/barfaces.h ${ui}/src/design/barfaces.cpp)
set_source_files_properties(Tokens.qml PROPERTIES QT_QML_SINGLETON_TYPE TRUE)
set_source_files_properties(${ui}/qml/design/motion/CoverPose.qml PROPERTIES QT_RESOURCE_ALIAS CoverPose.qml)
qt_add_qml_module(mars-motion-check
    URI Mars
    VERSION 1.0
    OUTPUT_DIRECTORY ${CMAKE_CURRENT_BINARY_DIR}/Mars
    QML_FILES Tokens.qml ${ui}/qml/design/motion/CoverPose.qml
)
qt_add_resources(mars-motion-check "feels" PREFIX "/" BASE ${ui} FILES ${ui}/feels.json)
target_include_directories(mars-motion-check PRIVATE ${ui}/src ${motion} ${ui}/src/design)
target_compile_definitions(mars-motion-check PRIVATE QT_NO_KEYWORDS)
target_link_libraries(mars-motion-check PRIVATE Qt6::Core Qt6::Qml Qt6::Quick Qt6::Test)
