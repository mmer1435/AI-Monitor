#include "board.h"
#include "ui.h"
#include "wire.h"
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"
#include "nvs_flash.h"
#include "esp_err.h"

static wire_view_t frame;

void app_main(void)
{
    // Never erase user NVS during startup. No task data is persisted.
    ESP_ERROR_CHECK(nvs_flash_init());
    board_init();
    board_lock(0);
    ui_init();
    ui_render(&frame);
    board_unlock();
    wire_start();
    vTaskDelay(pdMS_TO_TICKS(100));
    bool lit = false;
    for (;;) {
        bool changed = wire_receive(&frame);
        bool light = !frame.locked && !frame.asleep;
        if (!light) board_backlight(false);
        board_lock(0);
        if (changed) {
            ui_render(&frame);
            wire_displayed(&frame);
        }
        ui_tick();
        board_unlock();
        if (!lit && light) {
            // Flush the replacement frame before exposing it after a lock.
            vTaskDelay(pdMS_TO_TICKS(80));
        }
        if (light) board_backlight(true);
        lit = light;
        vTaskDelay(pdMS_TO_TICKS(80));
    }
}
