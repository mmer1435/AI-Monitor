cmake_minimum_required(VERSION 3.18)
set(IDF_TARGET "esp32s3")
set(PROJECT_VER "5.1.10")
include($ENV{IDF_PATH}/tools/cmake/project.cmake)
project(ai_monitor)

# Windows Xtensa GCC 14.2 ICE in the IRA pass at -Og, IDF 5.5.2.
# Keep the workaround local to the RGB driver, without patching the SDK.
if(CMAKE_HOST_WIN32 AND CMAKE_C_COMPILER_VERSION VERSION_EQUAL "14.2.0")
    idf_component_get_property(lcd_lib esp_lcd COMPONENT_LIB)
    idf_component_get_property(lcd_dir esp_lcd COMPONENT_DIR)
    set_property(SOURCE "${lcd_dir}/rgb/esp_lcd_panel_rgb.c"
                 TARGET_DIRECTORY ${lcd_lib} APPEND PROPERTY COMPILE_OPTIONS "-O2")
endif()
