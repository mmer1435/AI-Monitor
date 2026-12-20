#pragma once
#include "wire.h"

/* Call under the board LVGL lock after display registration. The view is copied.
 * ui_tick runs periodically (80 ms) even if no new data arrives. */
void ui_init(void);
void ui_render(const wire_view_t *view);
void ui_tick(void);
void ui_frame_done(void);
/* Read-only aggregate for USB demo acceptance, safe outside the UI lock. */
uint32_t ui_demo_lamp_frames(void);
