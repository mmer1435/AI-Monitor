/* Waveshare ESP32-S3-Touch-LCD-4.3, SKU 25948. Pinout and ST7262 timings
 * from Waveshare's 08_lvgl_Porting example. See BOARD.md for provenance. */
#include "board.h"
#include "ui.h"
#include <stdint.h>
#include "driver/gpio.h"
#include "driver/i2c_master.h"
#include "esp_attr.h"
#include "esp_err.h"
#include "esp_lcd_panel_ops.h"
#include "esp_lcd_panel_rgb.h"
#include "esp_timer.h"
#include "freertos/FreeRTOS.h"
#include "freertos/semphr.h"
#include "freertos/task.h"
#include "lvgl.h"

enum {
    WIDTH = 800, HEIGHT = 480, BOUNCE_LINES = 10,
    EXIO_TOUCH_RESET = 1 << 1, EXIO_BACKLIGHT = 1 << 2,
    EXIO_LCD_RESET = 1 << 3, EXIO_SD_CS = 1 << 4,
    /* EXIO5=0 routes GPIO19/20 to USB. The UART0 bridge is independent. */
    EXIO_IDLE = EXIO_LCD_RESET | EXIO_SD_CS | EXIO_TOUCH_RESET,
    TOUCH_INT = GPIO_NUM_4,
};

_Static_assert(LV_COLOR_DEPTH == 16, "RGB565 required");
_Static_assert(HEIGHT % BOUNCE_LINES == 0, "RGB DMA requires complete stripes");
static SemaphoreHandle_t ui_mutex, frame_done;
static esp_lcd_panel_handle_t panel;
static i2c_master_dev_handle_t outputs, touch;
static lv_indev_t *pointer;
static bool lit;

bool board_lock(int timeout_ms)
{
    TickType_t ticks = timeout_ms <= 0 ? portMAX_DELAY : pdMS_TO_TICKS(timeout_ms);
    return xSemaphoreTakeRecursive(ui_mutex, ticks) == pdTRUE;
}

void board_unlock(void)
{
    xSemaphoreGiveRecursive(ui_mutex);
}

static uint32_t now_ms(void)
{
    return (uint32_t)(esp_timer_get_time() / 1000);
}

static i2c_master_dev_handle_t device(i2c_master_bus_handle_t bus, uint8_t address)
{
    const i2c_device_config_t config = {
        .dev_addr_length = I2C_ADDR_BIT_LEN_7,
        .device_address = address,
        .scl_speed_hz = 400000,
    };
    i2c_master_dev_handle_t handle;
    ESP_ERROR_CHECK(i2c_master_bus_add_device(bus, &config, &handle));
    return handle;
}

static esp_err_t set_outputs(uint8_t bits)
{
    return i2c_master_transmit(outputs, &bits, 1, 30);
}

void board_backlight(bool enabled)
{
    board_lock(0);
    if (enabled != lit) {
        /* Keep the reset pins, card select and USB mux stable across sleep. */
        uint8_t target = EXIO_IDLE | (enabled ? EXIO_BACKLIGHT : 0);
        if (set_outputs(target) == ESP_OK) {
            lit = enabled;
        }
        if (pointer) {
            lv_indev_reset(pointer, NULL);
            lv_indev_wait_release(pointer);
        }
    }
    board_unlock();
}

static void init_io(void)
{
    const i2c_master_bus_config_t config = {
        .i2c_port = I2C_NUM_0,
        .sda_io_num = GPIO_NUM_8,
        .scl_io_num = GPIO_NUM_9,
        .clk_source = I2C_CLK_SRC_DEFAULT,
        .glitch_ignore_cnt = 7,
        .flags.enable_internal_pullup = true,
    };
    i2c_master_bus_handle_t bus;
    ESP_ERROR_CHECK(i2c_new_master_bus(&config, &bus));
    i2c_master_dev_handle_t mode = device(bus, 0x24);
    outputs = device(bus, 0x38);
    const uint8_t enable_output = 0x01;
    ESP_ERROR_CHECK(i2c_master_transmit(mode, &enable_output, 1, 100));

    /* GT911 latches its address at reset release. INT low selects 0x5D. */
    ESP_ERROR_CHECK(set_outputs(EXIO_IDLE & ~EXIO_TOUCH_RESET));
    vTaskDelay(pdMS_TO_TICKS(100));
    ESP_ERROR_CHECK(gpio_set_direction(TOUCH_INT, GPIO_MODE_OUTPUT));
    ESP_ERROR_CHECK(gpio_set_level(TOUCH_INT, 0));
    vTaskDelay(pdMS_TO_TICKS(100));
    ESP_ERROR_CHECK(set_outputs(EXIO_IDLE));
    vTaskDelay(pdMS_TO_TICKS(200));
    ESP_ERROR_CHECK(gpio_set_direction(TOUCH_INT, GPIO_MODE_INPUT));
    if (i2c_master_probe(bus, 0x5d, 30) == ESP_OK) {
        touch = device(bus, 0x5d);
    } else if (i2c_master_probe(bus, 0x14, 30) == ESP_OK) {
        touch = device(bus, 0x14);
    }
}

static void read_touch(lv_indev_t *indev, lv_indev_data_t *data)
{
    static lv_point_t last;
    static bool down, block;
    static uint32_t when;
    const uint8_t reg[] = {0x81, 0x4e};
    const uint8_t clear[] = {0x81, 0x4e, 0};
    uint8_t packet[9];  /* GT911 status + one contact */
    esp_err_t err = i2c_master_transmit_receive(touch, reg, sizeof(reg),
                                               packet, sizeof(packet), 15);
    if (err == ESP_OK && (packet[0] & 0x80)) {
        err = i2c_master_transmit(touch, clear, sizeof(clear), 15);
        uint8_t count = packet[0] & 0x0f;
        int x = packet[2] | (packet[3] << 8);
        int y = packet[4] | (packet[5] << 8);
        if (count == 0) {
            down = block = false;
        } else if (count != 1 || x >= WIDTH || y >= HEIGHT) {
            /* A second contact must not move the pending press to a new button. */
            block = true;
        } else if (!block) {
            last = (lv_point_t){ .x = x, .y = y };
            when = now_ms();
            down = true;
        }
    }
    /* Keep the sensor live with the backlight off. On the sleeping screen
       only WAKE is registered, and the locked screen has no touch targets. */
    if (err != ESP_OK || (down && now_ms() - when > 150)) {
        block = down || block;
    }
    if (block) {
        lv_indev_wait_release(indev);
        down = false;
    }
    data->point = last;
    data->state = down ? LV_INDEV_STATE_PRESSED : LV_INDEV_STATE_RELEASED;
}

/* IDF 5.5 advances the bounce-buffer source before this callback. */
static bool IRAM_ATTR on_frame_done(esp_lcd_panel_handle_t lcd,
                                   const esp_lcd_rgb_panel_event_data_t *event, void *ctx)
{
    (void)lcd;
    (void)event;
    BaseType_t wake = pdFALSE;
    xSemaphoreGiveFromISR((SemaphoreHandle_t)ctx, &wake);
    return wake == pdTRUE;
}

static void flush(lv_display_t *display, const lv_area_t *area, uint8_t *pixels)
{
    (void)area;
    if (lv_display_flush_is_last(display)) {
        /* In DIRECT mode the pointer is a complete driver-owned framebuffer.
         * Do not expose partial updates, or let LVGL reuse the scanned buffer. */
        ESP_ERROR_CHECK(esp_lcd_panel_draw_bitmap(panel, 0, 0, WIDTH, HEIGHT, pixels));
        xSemaphoreTake(frame_done, 0);
        if (xSemaphoreTake(frame_done, pdMS_TO_TICKS(120)) != pdTRUE) {
            ESP_ERROR_CHECK(esp_lcd_rgb_panel_restart(panel));
            if (xSemaphoreTake(frame_done, pdMS_TO_TICKS(120)) != pdTRUE) {
                ESP_ERROR_CHECK(ESP_ERR_TIMEOUT);
            }
        }
        ui_frame_done();
    }
    lv_display_flush_ready(display);
}

static void init_panel(void)
{
    const esp_lcd_rgb_panel_config_t rgb = {
        .clk_src = LCD_CLK_SRC_DEFAULT,
        .timings = {
            .pclk_hz = 16000000,
            .h_res = WIDTH, .v_res = HEIGHT,
            .hsync_pulse_width = 4, .hsync_back_porch = 8, .hsync_front_porch = 8,
            .vsync_pulse_width = 4, .vsync_back_porch = 8, .vsync_front_porch = 8,
            .flags.pclk_active_neg = 1,
        },
        .data_width = 16, .bits_per_pixel = 16,
        .num_fbs = 2, .dma_burst_size = 64,
        .bounce_buffer_size_px = WIDTH * BOUNCE_LINES,
        .hsync_gpio_num = 46, .vsync_gpio_num = 3, .de_gpio_num = 5,
        .pclk_gpio_num = 7, .disp_gpio_num = -1,
        .data_gpio_nums = {14, 38, 18, 17, 10, 39, 0, 45, 48, 47, 21, 1, 2, 42, 41, 40},
        .flags.fb_in_psram = 1,
    };
    const esp_lcd_rgb_panel_event_callbacks_t callbacks = {
        .on_frame_buf_complete = on_frame_done,
    };
    ESP_ERROR_CHECK(esp_lcd_new_rgb_panel(&rgb, &panel));
    ESP_ERROR_CHECK(esp_lcd_rgb_panel_register_event_callbacks(panel, &callbacks, frame_done));
    ESP_ERROR_CHECK(esp_lcd_panel_reset(panel));
    ESP_ERROR_CHECK(esp_lcd_panel_init(panel));
}

static void ui_loop(void *unused)
{
    (void)unused;
    for (;;) {
        board_lock(0);
        uint32_t delay = lv_timer_handler();
        board_unlock();
        if (delay > 16) delay = 16;
        vTaskDelay(pdMS_TO_TICKS(delay ? delay : 1));
    }
}

void board_init(void)
{
    ui_mutex = xSemaphoreCreateRecursiveMutex();
    frame_done = xSemaphoreCreateBinary();
    ESP_ERROR_CHECK(ui_mutex && frame_done ? ESP_OK : ESP_ERR_NO_MEM);
    init_io();
    init_panel();
    lv_init();
    lv_tick_set_cb(now_ms);
    void *first, *second;
    ESP_ERROR_CHECK(esp_lcd_rgb_panel_get_frame_buffer(panel, 2, &first, &second));
    lv_display_t *display = lv_display_create(WIDTH, HEIGHT);
    ESP_ERROR_CHECK(display ? ESP_OK : ESP_ERR_NO_MEM);
    lv_display_set_color_format(display, LV_COLOR_FORMAT_RGB565);
    /* LCD starts on frame 0. Draw the first LVGL image into frame 1. */
    lv_display_set_buffers(display, second, first, WIDTH * HEIGHT * 2, LV_DISPLAY_RENDER_MODE_DIRECT);
    lv_display_set_flush_cb(display, flush);
    if (touch) {
        pointer = lv_indev_create();
        ESP_ERROR_CHECK(pointer ? ESP_OK : ESP_ERR_NO_MEM);
        lv_indev_set_type(pointer, LV_INDEV_TYPE_POINTER);
        lv_indev_set_display(pointer, display);
        lv_indev_set_read_cb(pointer, read_touch);
        lv_timer_set_period(lv_indev_get_read_timer(pointer), 16);
    }
    BaseType_t created = xTaskCreatePinnedToCore(ui_loop, "lvgl", 12288, NULL, 4, NULL, 1);
    ESP_ERROR_CHECK(created == pdPASS ? ESP_OK : ESP_ERR_NO_MEM);
}
