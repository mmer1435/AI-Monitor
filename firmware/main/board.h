#pragma once

#include <stdbool.h>

#ifdef __cplusplus
extern "C" {
#endif

/* Call once on CPU0. The backlight stays off until the first frame is ready. */
void board_init(void);
/* Every task outside the LVGL timer must hold this recursive mutex for LVGL calls.
 * A non-positive timeout waits indefinitely. */
bool board_lock(int timeout_ms);
void board_unlock(void);
void board_backlight(bool enabled);

#ifdef __cplusplus
}
#endif
