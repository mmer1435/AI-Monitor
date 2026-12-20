#pragma once
#include <stdbool.h>
#include <stdint.h>
#include <string.h>

typedef struct {
    int id, step, total, count;
    char status[32], title[128], target[33];
    int done;
    char elapsed[16];
    bool stale;
    int index;
    char detail[256];
    bool stats;
    char tools[32], tokens[32], model[64], source[64];
    char window[24], turn[33];
    char permit[33], wait[16];
    bool danger, can_decide;
    // Device-local continuity across accepted frames. Never serialized.
    uint32_t pin_epoch;
} wire_app_t;

static inline bool wire_pin_eligible(const wire_app_t *a)
{
    return a->turn[0] && a->target[0] && !a->stale && !a->permit[0] &&
        !a->danger && !a->can_decide &&
        (!strcmp(a->status,"执行中") || !strcmp(a->status,"生成中") ||
         !strcmp(a->status,"思考中") || !strcmp(a->status,"重试中") ||
         !strcmp(a->status,"已完成"));
}

typedef struct {
    char target[33], kind[20], title[144];
    int app;
    bool stale;
    char elapsed[16];
} wire_request_t;

typedef struct {
    bool online, locked, asleep, demo;
    uint32_t rev, connection;
    char clock[32], zone[40], date[64];
    int app_count, request_count, pending, waiting, review;
    wire_app_t apps[5];
    wire_request_t requests[4];
    int page, pages;
    char detail[384];
    char options[4][96];
    int option_count;
    bool high;
    char selected[33];
    uint32_t focus_id, focus_code;
    char focus_target[33];
} wire_view_t;

void wire_start(void);
bool wire_receive(wire_view_t *view);
void wire_displayed(const wire_view_t *view);
bool wire_touch(const char *action, const char *target, int value);
