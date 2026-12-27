cmake_minimum_required(VERSION 3.21)
project(mars-removal-check LANGUAGES CXX)

set(CMAKE_CXX_STANDARD 20)
set(CMAKE_CXX_STANDARD_REQUIRED ON)

find_package(Qt6 6.12 REQUIRED COMPONENTS Core Qml Quick Test)
qt_standard_project_setup(REQUIRES 6.12)

set(qml ${CMAKE_CURRENT_SOURCE_DIR}/../../qml)
set(looked_at
    ${qml}/settings/apps/AppRemoval.qml
    ${qml}/settings/system/ExtensionJobs.qml
    ${qml}/design/parts/store/PlanFlow.qml
    ${qml}/design/parts/store/AurRevision.qml
    ${qml}/design/base/Pending.qml
    ${qml}/design/base/StorePlanning.qml)
set(stand_ins AppsFacts.qml AurSheet.qml ConfirmDialog.qml Core.qml Format.qml Menu.qml PlanSheet.qml Scene.qml
    Tokens.qml Topic.qml)
foreach(file IN LISTS looked_at)
    get_filename_component(name ${file} NAME)
    set_source_files_properties(${file} PROPERTIES QT_RESOURCE_ALIAS ${name})
endforeach()
set_source_files_properties(${qml}/design/base/StorePlanning.qml Core.qml Format.qml Tokens.qml
    PROPERTIES QT_QML_SINGLETON_TYPE TRUE)

qt_add_executable(mars-removal-check removalcheck.cpp)
qt_add_qml_module(mars-removal-check
    URI Mars
    VERSION 1.0
    NO_CACHEGEN
    OUTPUT_DIRECTORY ${CMAKE_CURRENT_BINARY_DIR}/Mars
    QML_FILES ${looked_at} ${stand_ins}
)
target_compile_definitions(mars-removal-check PRIVATE QT_NO_KEYWORDS)
target_link_libraries(mars-removal-check PRIVATE Qt6::Core Qt6::Qml Qt6::Quick Qt6::Test)
