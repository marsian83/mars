cmake_minimum_required(VERSION 3.21)
project(mars-topic-list-check LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

find_package(Qt6 6.12 REQUIRED COMPONENTS Core Network Qml Test)
qt_standard_project_setup(REQUIRES 6.12)

set(core ${CMAKE_CURRENT_SOURCE_DIR}/../../src/core)
qt_add_executable(mars-topic-list-check topiclistcheck.cpp
    ${core}/client.h ${core}/client.cpp ${core}/clienttopics.cpp
    ${core}/patch.h ${core}/patch.cpp
    ${core}/replylog.h ${core}/replylog.cpp
    ${core}/rowmodel.h ${core}/rowmodel.cpp
    ${core}/keptrows.h ${core}/keptrows.cpp
    ${core}/topic.h ${core}/topic.cpp)
target_include_directories(mars-topic-list-check PRIVATE ${core}/.. ${core})
target_compile_definitions(mars-topic-list-check PRIVATE QT_NO_KEYWORDS MARS_UI_BUILD="check")
target_link_libraries(mars-topic-list-check PRIVATE Qt6::Core Qt6::Network Qt6::Qml Qt6::Test)
