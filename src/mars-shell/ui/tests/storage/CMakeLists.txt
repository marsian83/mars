cmake_minimum_required(VERSION 3.21)
project(mars-storage-check LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

find_package(Qt6 6.12 REQUIRED COMPONENTS Core Qml Quick Test)
qt_standard_project_setup(REQUIRES 6.12)

set(facts ${CMAKE_CURRENT_SOURCE_DIR}/../../qml/settings/system/storage/StorageFacts.qml)
set_source_files_properties(${facts} PROPERTIES QT_RESOURCE_ALIAS StorageFacts.qml)
qt_add_executable(mars-storage-check storagecheck.cpp)
qt_add_qml_module(mars-storage-check
    URI Mars
    VERSION 1.0
    OUTPUT_DIRECTORY ${CMAKE_CURRENT_BINARY_DIR}/Mars
    QML_FILES ${facts}
)
target_compile_definitions(mars-storage-check PRIVATE QT_NO_KEYWORDS)
target_link_libraries(mars-storage-check PRIVATE Qt6::Core Qt6::Qml Qt6::Quick Qt6::Test)
