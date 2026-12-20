file(GLOB asset_sources "${CMAKE_CURRENT_LIST_DIR}/assets/*.c")
idf_component_register(
    SRCS "main.c" "wire.c" "board.c" "ui.c" ${asset_sources}
    INCLUDE_DIRS "." "assets"
    EMBED_FILES "assets/monitor.bin"
    PRIV_REQUIRES esp_app_format json esp_timer nvs_flash esp_driver_uart esp_driver_gpio
                  esp_driver_i2c esp_system esp_lcd esp_psram
)
