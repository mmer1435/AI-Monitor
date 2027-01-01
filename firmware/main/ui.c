/* AI Monitor device UI. LVGL 9.2.2, 800 x 480, no network or persistent task storage. */
#include "ui.h"
#include "esp_app_desc.h"
#include <stdatomic.h>
#include <stdio.h>
#include <string.h>
#include "lvgl.h"
#include "assets/monitor.h"

enum {
    BG = 0x0b0e14, CARD = 0x151a23, SOFT = 0x202836, EDGE = 0x2b3340,
    WHITE = 0xeff3fb, SUB = 0xa6b2c4, BLUE = 0x65aaff, GREEN = 0x42dcaa,
    TEAL = 0x57dabe, YELLOW = 0xffca57, RED = 0xff718a, ORANGE = 0xfc974e,
    NAVY = 0x182f51, WINE = 0x74293f
};
typedef enum { HOME, DETAIL, QUEUE, REQUEST, SETTINGS, DIAGNOSTICS, EXITED } page_t;
typedef enum {
    NONE, TO_HOME, TO_QUEUE, TO_SETTINGS, TO_DIAGNOSTICS,
    OPEN_APP, NEXT_APP, OPEN_REQUEST, NEXT_QUEUE, NEXT_REQUEST,
    FOCUS_APP, FOCUS_REQUEST, ALLOW, DENY, CHOOSE, PULSE, PRIVACY, SLEEP, WAKE, TRY_DEMO, GUIDE, NEXT_SCENE, LEAVE_DEMO
} action_t;
typedef struct { action_t action; int value; } tap_t;
static const char *const names[] = {"Codex", "DSH", "豆包", "Kimi Code", "WorkBuddy"};

/* Timer-only updates keep the same widgets and never interrupt a long press. */
static wire_view_t model;
static page_t page;
static int app_id;
static char request_id[33];
static lv_obj_t *canvas, *clock_label, *app_time[5], *request_time[4], *hold_bar;
/* Five cards on HOME, or a status and up to five step markers on DETAIL. */
static lv_obj_t *lamps[6], *pressed, *notice, *allow_button;
static lv_timer_t *lamp_timer;
static uint32_t lamp_origin, lamp_slot;
static bool lamp_changed;
static _Atomic uint32_t demo_lamp_frames;
static lv_obj_t *fps_label, *wait_label, *stat_text[3];
static uint32_t fps_start, frame_count;
static char rate[24] = "--.- FPS";

// Count a batch of animated lamps once, only after the last flush completed.
void ui_frame_done(void)
{
    frame_count++;
    if(lamp_changed && model.demo)
        atomic_fetch_add_explicit(&demo_lamp_frames, 1, memory_order_relaxed);
    lamp_changed = false;
}

uint32_t ui_demo_lamp_frames(void)
{
    return atomic_load_explicit(&demo_lamp_frames, memory_order_relaxed);
}

static int lamp_count;
static bool pulse = true, hidden, sleeping;
static uint32_t pressed_at, exited_at, notice_at;
static tap_t pending, pressing;
static bool deferred_home;
static const char *const results[] = {"", "已切换到应用窗口", "应用已在前台",
    "未切换，请点击电脑任务栏", "未找到应用窗口", "未确认切换，请在电脑查看", "目标已更新，请重新点击"};
static uint32_t result_at;
static bool result_live, turning;
static uint32_t pin_at, turn_at;

/* Offline preview owns no serial target. A received frame always preempts it. */
static bool preview, guide, saved_hidden;
static uint32_t preview_at;
static int scene;
static const wire_app_t samples[5] = {
    {.id=0,.title="实现触摸屏的多任务界面",.status="执行中",.elapsed="02:18",
     .stats=true,.tools="16 次",.tokens="8,640",.model="示例模型",.step=3,.done=2,.total=4,
     .detail="steps\n+读取屏幕参数\n+生成卡片布局\n*调整触摸反馈\n-检查界面显示"},
    {.id=1,.title="分析电路板的电源设计",.status="思考中",.elapsed="01:42",.step=2,.done=1,.total=5},
    {.id=3,.title="导出桌面工具的测试报告",.status="待确认",.elapsed="00:36",.permit="sample",
     .wait="00:12",.detail="是否将示例报告保存到本地？仅供演示，不会写入任何文件。",.can_decide=true},
    {.id=4,.title="整理本周项目清单",.status="已完成",.elapsed="04:26",.step=5,.done=5,.total=5},
    {.id=2,.status="空闲中"}
};

static void set_scene(int n)
{
    scene=n;
    preview_at=lv_tick_get();
    memset(&model,0,sizeof(model));
    model.online=model.demo=true;
    model.app_count=n==1 ? 1 : 5;
    memcpy(model.apps,samples,model.app_count*sizeof(wire_app_t));
    strcpy(model.clock,"DEMO");
    strcpy(model.zone,"本地示例");
    if(n==2) {
        wire_app_t *a=&model.apps[0];
        strcpy(a->status,"已完成");
        strcpy(a->elapsed,"03:52");
        strcpy(a->detail,"steps\n+读取屏幕参数\n+生成卡片布局\n+调整触摸反馈\n+检查界面显示");
        a->step=a->done=4;
    }
    page=HOME;
}

static void cancel_preview(void)
{
    if(preview) hidden=saved_hidden;
    preview=guide=false;
    page=HOME;
    memset(&model,0,sizeof(model));
    pending=(tap_t){0};
    turning=result_live=deferred_home=false;
    request_id[0]=0;
}

static bool eq(const char *a, const char *b) { return strcmp(a, b) == 0; }
static bool valid_id(int id) { return id >= 0 && id < 5; }
static const char *name(int id) { return valid_id(id) ? names[id] : "AI"; }

static int current_app(void)
{
    for(int i = 0; i < model.app_count; i++)
        if(model.apps[i].id == app_id) return i;
    return -1;
}

static int current_request(void)
{
    if(request_id[0]) {
        for(int i = 0; i < model.request_count; i++)
            if(eq(request_id, model.requests[i].target)) return i;
    }
    return -1;
}

static uint32_t accent(const char *status)
{
    if(eq(status,"执行中") || eq(status,"思考中") || eq(status,"生成中")) return BLUE;
    if(eq(status,"已完成") || eq(status,"空闲中")) return GREEN;
    if(eq(status,"高危操作") || eq(status,"执行失败")) return RED;
    if(eq(status,"重试中") || eq(status,"已中断") || eq(status,"读取异常")) return ORANGE;
    if(eq(status,"未更新进度") || eq(status,"等待输入") || eq(status,"待审批") || eq(status,"待确认") || eq(status,"待复核")) return YELLOW;
    return SUB;
}

static lv_obj_t *rect(int x, int y, int w, int h, uint32_t color, int radius)
{
    lv_obj_t *o = lv_obj_create(canvas);
    lv_obj_remove_style_all(o);
    lv_obj_remove_flag(o, LV_OBJ_FLAG_SCROLLABLE | LV_OBJ_FLAG_CLICKABLE | LV_OBJ_FLAG_PRESS_LOCK);
    lv_obj_set_pos(o, x, y);
    lv_obj_set_size(o, w, h);
    lv_obj_set_style_radius(o, radius, 0);
    lv_obj_set_style_bg_color(o, lv_color_hex(color), 0);
    lv_obj_set_style_bg_opa(o, LV_OPA_COVER, 0);
    return o;
}

static lv_obj_t *label(int x, int y, int w, const char *s, const lv_font_t *font,
                       uint32_t color, lv_text_align_t align)
{
    lv_obj_t *o = lv_label_create(canvas);
    lv_obj_remove_style_all(o);
    lv_obj_remove_flag(o, LV_OBJ_FLAG_CLICKABLE | LV_OBJ_FLAG_SCROLLABLE);
    lv_obj_set_pos(o, x, y - font->line_height / 2);
    lv_obj_set_size(o, w, font->line_height);
    lv_obj_set_style_text_font(o, font, 0);
    lv_obj_set_style_text_color(o, lv_color_hex(color), 0);
    lv_obj_set_style_text_align(o, align, 0);
    lv_label_set_text(o, s);
    lv_label_set_long_mode(o, LV_LABEL_LONG_DOT);
    return o;
}

static void paragraph(int x, int y, int w, int h, const char *s, uint32_t color)
{
    lv_obj_t *o = label(x, y + 13, w, s, &body, color, LV_TEXT_ALIGN_LEFT);
    lv_obj_set_height(o, h);
    lv_label_set_text(o, s);
}

static void icon(int id, int size_index, int cx, int cy)
{
    if(!valid_id(id)) return;
    const lv_image_dsc_t *src = &icons[size_index][id];
    lv_obj_t *o = lv_image_create(canvas);
    lv_obj_remove_flag(o, LV_OBJ_FLAG_CLICKABLE | LV_OBJ_FLAG_SCROLLABLE);
    lv_image_set_src(o, src);
    lv_obj_set_pos(o, cx - src->header.w / 2, cy - src->header.h / 2);
}

/* Absolute 33, 33, 34 ms deadlines. A late callback skips missed slots instead
 * of replaying a burst or stretching the two-second cycle. Keep the anchor
 * close to now so unsigned subtraction also works across a tick wrap. */
enum { LAMP_FPS = 30, LAMP_CYCLE_MS = 2000 };

static void update_lamps(lv_timer_t *timer)
{
    uint32_t now = lv_tick_get();
    uint32_t phase = (now - lamp_origin) % LAMP_CYCLE_MS;
    lamp_origin = now - phase;
    uint32_t slot = ((phase + 1) * LAMP_FPS - 1) / 1000;
    uint32_t next = (slot + 1) * 1000 / LAMP_FPS;
    lv_timer_set_period(timer, next - phase);
    if(slot == lamp_slot) return;
    lamp_slot = slot;
    uint32_t level = slot <= LAMP_FPS ? slot : 2 * LAMP_FPS - slot;
    lv_opa_t opacity = 100 + level * 155 / LAMP_FPS;
    for(int i=0; i<lamp_count; i++)
        lv_obj_set_style_bg_opa(lamps[i], opacity, 0);
    lamp_changed = true;
    /* Coalesce the dirty lamp rectangles into the next LVGL refresh. */
    lv_timer_ready(lv_display_get_refr_timer(lv_obj_get_display(canvas)));
}

static void status_lamp(int x, int y, uint32_t color, bool breathe)
{
    if(color == SUB) return;
    lv_obj_t *o = rect(x-7, y-7, 14, 14, color, 7);
    if(pulse && breathe && lamp_timer && lamp_count < (int)(sizeof(lamps)/sizeof(lamps[0])))
        lamps[lamp_count++] = o;
}

static void lamp(int x, int y, uint32_t color)
{
    status_lamp(x, y, color, color == BLUE);
}

/* Defer destructive page changes until the LVGL dispatcher has returned. */
static void tap_event(lv_event_t *e)
{
    lv_obj_t *target = lv_event_get_current_target(e);
    uintptr_t token = (uintptr_t)lv_event_get_user_data(e);
    action_t action = (action_t)(token >> 8);
    switch(lv_event_get_code(e)) {
    case LV_EVENT_PRESSED:
        if(deferred_home && !pressed) break; // release must redraw before a second tap
        pressed = target;
        pressing = (tap_t){action, (int)(token & 255)};
        pressed_at = lv_tick_get();
        break;
    case LV_EVENT_PRESS_LOST:
        if(pressed == target) pressed = NULL;
        break;
    case LV_EVENT_CLICKED:
        if(pressed != target) return;
        pressed = NULL;
        if(action == ALLOW && hold_bar && lv_tick_elaps(pressed_at) < 1500) return;
        if(!pending.action) pending = (tap_t){ action, (int)(token & 255) };
        break;
    default:
        break;
    }
}

static lv_obj_t *area(int x, int y, int w, int h, action_t action, int index)
{
    lv_obj_t *o = rect(x, y, w, h, BLUE, 10);
    lv_obj_set_style_bg_opa(o, LV_OPA_TRANSP, 0);
    lv_obj_set_style_bg_opa(o, LV_OPA_10, LV_STATE_PRESSED);
    lv_obj_add_flag(o, LV_OBJ_FLAG_CLICKABLE);
    uintptr_t token = ((uintptr_t)action << 8) | (unsigned)index;
    lv_obj_add_event_cb(o, tap_event, LV_EVENT_ALL, (void *)token);
    return o;
}

static lv_obj_t *button(int x, int y, int w, int h, const char *text, uint32_t bg,
                        uint32_t fg, action_t action, int value)
{
    rect(x, y, w, h, bg, 10);
    label(x+8, y+h/2, w-16, text, &body, fg, LV_TEXT_ALIGN_CENTER);
    return area(x, y, w, h, action, value);
}

static void header(const char *title, action_t back, action_t next)
{
    rect(20, 54, 760, 1, EDGE, 0);
    button(12, 3, 116, 48, "<  返回", BG, BLUE, back, 0);
    label(136, 27, 528, title, &body, WHITE, LV_TEXT_ALIGN_CENTER);
    if(next) button(664, 3, 124, 48, "下一页 >", BG, BLUE, next, 0);
}

static const char *summary(const wire_app_t *a)
{
    if(hidden) return "已隐藏任务内容";
    if(a->title[0]) return a->title;
    return accent(a->status) == BLUE ? "正在工作中" : "";
}

static void home(void)
{
    char buf[96];
    label(18, 26, 150, "AI Monitor", &heading, WHITE, LV_TEXT_ALIGN_LEFT);
    rect(164, 11, 90, 30, model.demo ? NAVY : 0x133931, 8);
    label(164, 26, 90, model.demo ? "模拟演示" : "连接正常", &small, model.demo ? BLUE : TEAL, LV_TEXT_ALIGN_CENTER);
    label(272, 26, 100, preview ? "离线体验" : "USB 已连接", &small, SUB, LV_TEXT_ALIGN_LEFT);
    if(preview) label(374, 26, 92, "点按卡片", &small, SUB, LV_TEXT_ALIGN_LEFT);
    else fps_label = label(374, 26, 92, rate, &small, SUB, LV_TEXT_ALIGN_LEFT);
    int n = model.app_count;
    if(n == 0) {
        label(30, 139, 740, model.zone, &body, SUB, LV_TEXT_ALIGN_CENTER);
        clock_label = label(20, 205, 760, model.clock, &digits, WHITE, LV_TEXT_ALIGN_CENTER);
        label(20, 274, 760, model.date, &body, WHITE, LV_TEXT_ALIGN_CENTER);
        label(20, 345, 760, "当前没有运行中的 AI", &small, SUB, LV_TEXT_ALIGN_CENTER);
    } else {
        label(470, 26, 155, model.zone, &small, SUB, LV_TEXT_ALIGN_RIGHT);
        clock_label = label(630, 26, 150, model.clock, &body, WHITE, LV_TEXT_ALIGN_RIGHT);
    }
    for(int i=0; i<n; i++) {
        const wire_app_t *a = &model.apps[i];
        uint32_t color = accent(a->status);
        int y = 52 + i*370/n, h = 370/n - 6;
        int logo_idx = 6-n, size = icons[logo_idx][0].header.w;
        int x = 55 + size;
        int line = y + (n==1 ? 80 : n==2 ? 46 : h/2-14);
        rect(12, y, 776, h, CARD, 12);
        if(eq(a->status,"空闲中")) {
            line=y+h/2;
            icon(a->id,logo_idx,32+size/2,line);
            label(x,line,455-x,name(a->id),n<4 ? &heading : &body,WHITE,LV_TEXT_ALIGN_LEFT);
            status_lamp(478,line,GREEN,true);
            label(495,line,120,a->status,&body,GREEN,LV_TEXT_ALIGN_LEFT);
            area(12,y,776,h,OPEN_APP,i);
            continue;
        }
        icon(a->id, logo_idx, 32+size/2, n == 1 ? y+84 : y+h/2);
        if(a->count>1) snprintf(buf, sizeof(buf), "%s    %d/%d", name(a->id), a->index, a->count);
        else snprintf(buf, sizeof(buf), "%s", name(a->id));
        label(x, line, 455-x, buf, n<4 ? &heading : &body, WHITE, LV_TEXT_ALIGN_LEFT);
        lamp(478, line, color);
        label(495, line, 120, a->status, &body, color, LV_TEXT_ALIGN_LEFT);
        app_time[i] = label(610, line, 138, a->elapsed, &body, WHITE, LV_TEXT_ALIGN_RIGHT);
        label(754, y+h/2, 26, ">", &body, SUB, LV_TEXT_ALIGN_CENTER);
        int title_y = n==1 ? y+205 : n==2 ? y+91 : y+h/2+14;
        if(n==1) {
            if(!hidden && a->stats) {
                if(a->tools[0]) {
                    snprintf(buf,sizeof(buf),"工具调用    %s",a->tools);
                    stat_text[0]=label(48, y+323, 338, buf, &small, SUB, LV_TEXT_ALIGN_LEFT);
                }
                if(a->tokens[0]) {
                    snprintf(buf,sizeof(buf),"Token    %s",a->tokens);
                    stat_text[1]=label(400, y+323, 348, buf, &small, SUB, LV_TEXT_ALIGN_RIGHT);
                }
            }
            rect(42, y+166, 710, 1, EDGE, 0);
            label(48, title_y, 110, a->stale ? "原任务" : "当前任务", &body, SUB, LV_TEXT_ALIGN_LEFT);
        }
        bool progress = !hidden && !a->stale && a->total>0;
        label(x, title_y, (n>=3 && progress ? 610 : 740)-x, summary(a),
              n>=3 ? &small : &body, n==1 ? WHITE : SUB, LV_TEXT_ALIGN_LEFT);
        if(progress) {
            int py = n<=2 ? y+h-(n==1 ? 81 : 38) : title_y;
            if(n<=2) {
                int left = n==1 ? 48 : x;
                int w = 592-left;
                int filled = (int)((int64_t)w*a->done/a->total);
                rect(left, py-4, w, 8, EDGE, 4);
                if(filled>0 && filled<=w) rect(left, py-4, filled, 8, color, 4);
            }
            snprintf(buf, sizeof(buf), "%d/%d", a->step, a->total);
            label(610, py, 138, buf, n>=3 ? &small : &body, color, LV_TEXT_ALIGN_RIGHT);
        }
        area(12, y, 776, h, OPEN_APP, i);
    }
    rect(16, 424, 768, 1, EDGE, 0);
    if(preview) {
        snprintf(buf,sizeof(buf),"场景  %d / 3",scene+1);
        label(12,452,250,buf,&body,SUB,LV_TEXT_ALIGN_CENTER);
        button(275,427,250,50,"下一页 >",BG,BLUE,NEXT_SCENE,0);
        button(538,427,250,50,"退出演示",BG,TEAL,LEAVE_DEMO,0);
        return;
    }
    button(12, 427, 250, 50, "首页", BG, BLUE, TO_HOME, 0);
    uint32_t count = (uint32_t)model.pending + (uint32_t)model.waiting;
    if(count>0) snprintf(buf, sizeof(buf), "待处理   %lu", (unsigned long)count);
    else snprintf(buf, sizeof(buf), "待处理");
    button(275, 427, 250, 50, buf, BG, count ? YELLOW : SUB, TO_QUEUE, 0);
    button(538, 427, 250, 50, "设置", BG, SUB, TO_SETTINGS, 0);
}

static void detail(int i)
{
    const wire_app_t *a = &model.apps[i];
    char text[96];
    if(a->count>1) snprintf(text, sizeof(text), "%s    %d/%d", name(a->id), a->index, a->count);
    else snprintf(text, sizeof(text), "%s", name(a->id));
    header(text, TO_HOME, a->count>1 ? NEXT_APP : NONE);
    if(preview) label(655,27,135,"模拟演示",&small,BLUE,LV_TEXT_ALIGN_CENTER);
    int width = lv_text_get_width(text, strlen(text), &body, 0);
    icon(a->id, 0, 376-width/2, 27);
    const char *field = a->stale ? "原任务" :
        (eq(a->status,"已打开") || eq(a->status,"读取异常")) ? "监测信息" : "当前任务";
    label(33, 92, 112, field, &small, SUB, LV_TEXT_ALIGN_LEFT);
    label(151, 92, 616, summary(a), &body, WHITE, LV_TEXT_ALIGN_LEFT);
    label(33, 138, 112, "当前状态", &small, SUB, LV_TEXT_ALIGN_LEFT);
    uint32_t color = accent(a->status);
    status_lamp(161, 138, color, color==BLUE || eq(a->status,"空闲中"));
    label(183, 138, 150, a->status, &body, color, LV_TEXT_ALIGN_LEFT);
    if(!hidden && !a->stale && a->total>0) {
        snprintf(text, sizeof(text), "步骤 %d/%d   已完成 %d", a->step, a->total, a->done);
        label(336, 138, 265, text, &small, SUB, LV_TEXT_ALIGN_LEFT);
    }


    if(a->window[0]) {
        snprintf(text,sizeof(text),"窗口状态  %s",a->window);
        label(602,138,165,text,&small,SUB,LV_TEXT_ALIGN_RIGHT);
    }
    // Match the 800 x 480 Windows preview. Empty fields occupy no column.
    const char *keys[] = {"工作时间", "工具调用", "Token", "当前模型"};
    const char *vals[] = {a->elapsed, a->tools, a->tokens, a->model};
    int col=0;
    for(int k=0; k<4; k++) {
        if(!*vals[k] || (k && (hidden || !a->stats)) || (!k && a->stale)) continue;
        int x=32+190*col++;
        label(x, 187, 174, keys[k], &small, SUB, LV_TEXT_ALIGN_LEFT);
        lv_obj_t *value=label(x, 215, 174, vals[k], &body, WHITE, LV_TEXT_ALIGN_LEFT);
        if(k==0) app_time[i]=value;
        else stat_text[k-1]=value;
    }
    rect(28, 243, 744, 1, EDGE, 0);
    if(!a->stale && a->permit[0]) {
        uint32_t tint = a->danger ? RED : YELLOW;
        rect(26, 256, 748, 130, CARD, 12);
        label(46, 280, 500, model.demo ? "模拟审批" : "审批请求", &small, tint, LV_TEXT_ALIGN_LEFT);
        label(555, 280, 82, "等待", &small, SUB, LV_TEXT_ALIGN_RIGHT);
        wait_label = label(645, 280, 105, a->wait, &small, tint, LV_TEXT_ALIGN_RIGHT);
        paragraph(46, 304, 705, 74, hidden ? "已隐藏请求说明" : a->detail, WHITE);
        if(!model.demo) {
            area(0, 243, 800, 150, FOCUS_APP, 0);
            button(26, 400, 748, 64, "在原应用审批", NAVY, WHITE, FOCUS_APP, 0);
        } else if(!hidden && a->can_decide) {
            allow_button = button(26, 400, 367, 64, a->danger ? "长按 1.5 秒允许" : "本次允许",
                                  a->danger ? WINE : 0x255fd5, WHITE, ALLOW, 1);
            if(a->danger) hold_bar = rect(85, 456, 1, 4, WHITE, 2);
            button(407, 400, 367, 64, "拒绝", SOFT, RED, DENY, 0);
        }
        return;
    }
    const char *content = a->detail[0] ? a->detail : summary(a);
    if(!hidden && !strncmp(content, "steps\n", 6)) {
        char lines[256];
        snprintf(lines, sizeof(lines), "%s", content+6);
        char *p = lines;
        for(int k=0; k<5 && *p; ++k) {
            char *end = strchr(p, '\n');
            if(end) *end = 0;
            if(a->stats && *p==' ') break; // legacy statistics suffix
            int y = 269 + k*46;
            if(*p == '-') {
                rect(38, y-7, 14, 14, SUB, 7);
                rect(40, y-5, 10, 10, BG, 5);
            } else if(*p == '+') lamp(45, y, GREEN);
            else if(*p == '*') lamp(45, y, color);
            if(*p) label(68, y, 690, p+1, &body, WHITE, LV_TEXT_ALIGN_LEFT);
            if(!end) break;
            p = end+1;
        }
    } else if(a->stats && !a->stale) {
        const char *caption=hidden ? "已隐藏任务内容" :
            eq(a->status,"已打开") ? "未获取到任务状态" : summary(a);
        label(40, 337, 720, *caption ? caption : "空闲", &body, WHITE, LV_TEXT_ALIGN_CENTER);
        if(!hidden && a->source[0])
            label(40, 384, 720, a->source, &small, SUB, LV_TEXT_ALIGN_CENTER);
    } else paragraph(34, 264, 732, 155, hidden ? "已隐藏任务内容" : content, WHITE);
    if(a->stale)
        label(34, 444, 720, eq(a->status,"未更新进度") ? "仅显示上次记录，有新进度后自动恢复" : "状态已过期，已停止提醒，请在原软件中核实", &small, YELLOW, LV_TEXT_ALIGN_LEFT);
    else if(!model.demo && a->target[0])
        area(0, 243, 800, 237, FOCUS_APP, 0);
}

static bool review(const wire_request_t *q) { return q->stale || eq(q->kind,"review"); }
static bool input(const wire_request_t *q) { return eq(q->kind,"input"); }

static void queue(void)
{
    char text[128];
    snprintf(text, sizeof(text), "待审批 %d   ·   等待输入 %d   ·   待复核 %d", model.pending, model.waiting, model.review);
    header(text, TO_HOME, model.pages>1 ? NEXT_QUEUE : NONE);
    if(!model.request_count) {
        label(16, 224, 768, "当前无待处理请求", &body, WHITE, LV_TEXT_ALIGN_CENTER);
        label(16, 268, 768, "新的提问和审批将在这里显示", &small, SUB, LV_TEXT_ALIGN_CENTER);
    }
    for(int i=0; i<model.request_count; i++) {
        const wire_request_t *q = &model.requests[i];
        int y = 64 + 96*i;
        rect(14, y, 772, 88, CARD, 12);
        icon(q->app, 2, 66, y+44);
        label(116, y+26, 314, name(q->app), &body, WHITE, LV_TEXT_ALIGN_LEFT);
        lamp(466, y+26, YELLOW);
        label(485, y+26, 120, review(q) ? "待复核" : input(q) ? "等待输入" : "待审批",
              &body, YELLOW, LV_TEXT_ALIGN_LEFT);
        request_time[i] = label(608, y+26, 130, q->elapsed, &small, SUB, LV_TEXT_ALIGN_RIGHT);
        label(116, y+60, 620, hidden ? "已隐藏请求说明" : q->title, &small, SUB, LV_TEXT_ALIGN_LEFT);
        if(!review(q)) {
            label(752, y+44, 24, ">", &body, SUB, LV_TEXT_ALIGN_LEFT);
            area(14, y, 772, 88, OPEN_REQUEST, i);
        }
    }
    if(model.pages>1) {
        snprintf(text, sizeof(text), "%d/%d", model.page, model.pages);
        label(300, 462, 200, text, &small, SUB, LV_TEXT_ALIGN_CENTER);
    }
}

static void request(int i)
{
    const wire_request_t *q = &model.requests[i];
    int position=0, actionable=0;
    for(int j=0; j<model.request_count; j++) {
        if(review(&model.requests[j])) continue;
        actionable++;
        if(j==i) position=actionable;
    }
    header(input(q) ? "等待输入" : "审批请求", TO_QUEUE, actionable>1 ? NEXT_REQUEST : NONE);
    icon(q->app, 2, 62, 109);
    label(113, 96, 355, name(q->app), &heading, WHITE, LV_TEXT_ALIGN_LEFT);
    label(113, 132, 355, model.demo ? "模拟请求" : "本机请求 · 只读", &small, BLUE, LV_TEXT_ALIGN_LEFT);
    bool ready = eq(model.selected, request_id) && !review(q);
    uint32_t color = ready && model.high ? RED : YELLOW;
    lamp(554, 94, color);
    label(575, 94, 55, "等待", &body, color, LV_TEXT_ALIGN_LEFT);
    request_time[i] = label(628, 94, 133, q->elapsed, &body, color, LV_TEXT_ALIGN_RIGHT);
    char pos[48];
    snprintf(pos, sizeof(pos), "%d/%d", position, actionable);
    label(580, 133, 180, pos, &small, SUB, LV_TEXT_ALIGN_RIGHT);
    label(32, 180, 112, "请求类型", &body, SUB, LV_TEXT_ALIGN_LEFT);
    label(164, 180, 585, !ready ? "正在同步" : model.high ? "高危操作" : input(q) ? "用户选择或回答" : "操作确认",
          &body, color, LV_TEXT_ALIGN_LEFT);
    rect(26, 208, 748, 178, CARD, 12);
    label(46, 234, 520, "请求说明", &small, SUB, LV_TEXT_ALIGN_LEFT);
    const char *content = model.detail[0] ? model.detail : q->title;
    paragraph(46, 256, 705, 120, hidden ? "已隐藏请求说明" : ready ? content : "正在读取请求说明…", WHITE);
    if(!ready || hidden) return;
    if(!model.demo) {
        label(36, 432, 720, "真实请求请在原软件中处理", &small, SUB, LV_TEXT_ALIGN_LEFT);
        area(0, 208, 800, 272, FOCUS_REQUEST, 0);
    } else if(input(q)) {
        if(!model.option_count) {
            label(36, 432, 720, "暂无可选内容", &body, SUB, LV_TEXT_ALIGN_LEFT);
            return;
        }
        int w = 756/model.option_count;
        for(int j=0; j<model.option_count; j++)
            button(26+j*w, 400, w-8, 64, model.options[j], NAVY, WHITE, CHOOSE, j+1);
    } else {
        allow_button = button(26, 400, 270, 64, model.high ? "长按 1.5 秒允许" : "本次允许",
                              model.high ? WINE : 0x255fd5, WHITE, ALLOW, 1);
        if(model.high) hold_bar = rect(37, 456, 1, 4, WHITE, 2);
        button(308, 400, 224, 64, "拒绝", SOFT, RED, DENY, 0);
        button(544, 400, 230, 64, "稍后", SOFT, WHITE, TO_HOME, 0);
    }
}

static void settings(void)
{
    header("设置", TO_HOME, NONE);
    button(22, 82, 368, 112, pulse ? "指示灯呼吸    开" : "指示灯呼吸    关", CARD, BLUE, PULSE, 0);
    button(410, 82, 368, 112, hidden ? "仅显示状态" : "跟随电脑隐私设置", CARD, TEAL, PRIVACY, 0);
    button(22, 212, 368, 112, "暂时黑屏", CARD, WHITE, SLEEP, 0);
    button(410, 212, 368, 112, "设备与通信", CARD, WHITE, TO_DIAGNOSTICS, 0);
    label(28, 378, 740, "本页设置仅在本次通电期间生效。暂时黑屏后触摸任意位置唤醒。", &small, SUB, LV_TEXT_ALIGN_LEFT);
    label(28, 414, 740, "应用、提醒、时间和主屏休眠请在电脑端设置。", &small, SUB, LV_TEXT_ALIGN_LEFT);
    char firmware[64];
    snprintf(firmware, sizeof(firmware), "本机固件版本  V%.31s", esp_app_get_description()->version);
    label(28, 450, 740, firmware, &small, SUB, LV_TEXT_ALIGN_LEFT);
}

static void diagnostics(void)
{
    header("设备与通信", TO_SETTINGS, NONE);
    char state[128], counts[96];
    snprintf(state, sizeof(state), "%s   ·   %s", model.online ? "已连接" : "离线", model.demo ? "模拟演示" : "本机监测");
    snprintf(counts, sizeof(counts), "%d 个应用   ·   快照 %lu", model.app_count, (unsigned long)model.rev);
    const char *keys[] = {"开发板", "显示与触摸", "USB 状态", "已同步", "图形库", "运行方式"};
    const char *vals[] = {"ESP32-S3-Touch-LCD-4.3", "800 × 480   ·   GT911", state, counts,
                          "LVGL 9   ·   RGB565", "任务只读，真实操作由电脑处理"};
    for(int i=0; i<6; i++) {
        label(34, 98+i*65, 180, keys[i], &body, SUB, LV_TEXT_ALIGN_LEFT);
        label(218, 98+i*65, 546, vals[i], &body, WHITE, LV_TEXT_ALIGN_RIGHT);
        if(i<5) rect(32, 130+i*65, 736, 1, EDGE, 0);
    }
}

static void redraw(void)
{
    /* A finger still down on a discarded page must not press the replacement. */
    for(lv_indev_t *dev=lv_indev_get_next(NULL); dev; dev=lv_indev_get_next(dev))
        if(lv_indev_get_state(dev)==LV_INDEV_STATE_PRESSED) lv_indev_wait_release(dev);
    pending = (tap_t){0};
    deferred_home = false;
    fps_label = wait_label = NULL;
    pressed = hold_bar = allow_button = notice = clock_label = NULL;
    memset(app_time, 0, sizeof(app_time));
    memset(stat_text, 0, sizeof(stat_text));
    memset(request_time, 0, sizeof(request_time));
    if(lamp_timer) lv_timer_pause(lamp_timer);
    lamp_count = 0;
    lamp_changed = false;
    lv_obj_clean(canvas);
    bool dark = sleeping || model.locked || model.asleep;
    lv_obj_set_style_bg_color(canvas, lv_color_hex(dark ? 0 : BG), 0);
    if(model.locked) return;
    if(dark) {
        area(0, 0, 800, 480, WAKE, 0);
        return;
    }
    if(!model.online) {
        if(guide) {
            header("连接教程",TO_HOME,NONE);
            const char *rows[]={
                "01     用 USB 数据线接入板上标有 UART 的 Type-C 口。",
                "02     烧录结束后，关闭网页串口和其他串口工具。",
                "03     将 Windows 客户端完整解压，运行 AI Monitor.exe。",
                "04     等待自动连接，或在设备连接页手动选择串口。"};
            for(int i=0;i<4;i++) {
                rect(46,83+i*73,708,62,CARD,10);
                label(68,114+i*73,670,rows[i],&body,WHITE,LV_TEXT_ALIGN_LEFT);
            }
            label(0,423,800,"首次仅显示状态，可在电脑的监测设置中调整。",&small,TEAL,LV_TEXT_ALIGN_CENTER);
        } else {
            rect(367,72,66,5,BLUE,2);
            label(0,122,800,"AI Monitor",&heading,WHITE,LV_TEXT_ALIGN_CENTER);
            label(0,168,800,"多应用任务状态屏",&body,SUB,LV_TEXT_ALIGN_CENTER);
            label(0,261,800,"等待电脑连接",&body,WHITE,LV_TEXT_ALIGN_CENTER);
            label(0,295,800,"Windows   /   USB 数据线   /   UART 接口",&small,SUB,LV_TEXT_ALIGN_CENTER);
            button(144,344,244,64,"体验演示",0x255fd5,WHITE,TRY_DEMO,0);
            button(412,344,244,64,"连接教程",SOFT,BLUE,GUIDE,0);
        }
        return;
    }
    if(page == DETAIL && current_app()<0) {
        page = EXITED;
        exited_at = lv_tick_get();
    }
    if(page == REQUEST && (current_request()<0 || review(&model.requests[current_request()])))
        page = QUEUE;
    if(page != REQUEST) request_id[0] = 0;
    switch(page) {
    case HOME: home(); break;
    case DETAIL: detail(current_app()); break;
    case QUEUE: queue(); break;
    case REQUEST: request(current_request()); break;
    case SETTINGS: settings(); break;
    case DIAGNOSTICS: diagnostics(); break;
    case EXITED:
        icon(app_id, 4, 400, 148);
        label(0, 228, 800, name(app_id), &heading, WHITE, LV_TEXT_ALIGN_CENTER);
        label(0, 275, 800, "应用已退出，3 秒后返回首页", &body, SUB, LV_TEXT_ALIGN_CENTER);
        area(0, 0, 800, 480, TO_HOME, 0);
        break;
    }
    if(lamp_count) {
        /* New objects start at the current phase, never at full brightness. */
        uint32_t previous = lamp_slot;
        lamp_slot = UINT32_MAX;
        lv_timer_reset(lamp_timer);
        update_lamps(lamp_timer);
        lamp_changed = lamp_slot != previous;
        lv_timer_resume(lamp_timer);
    }
}

static void feedback(const char *s)
{
    if(!notice) notice = label(170, 26, 460, "", &small, WHITE, LV_TEXT_ALIGN_CENTER);
    lv_obj_set_style_bg_color(notice, lv_color_hex(NAVY), 0);
    lv_obj_set_style_bg_opa(notice, LV_OPA_COVER, 0);
    lv_label_set_text(notice, s);
    notice_at = lv_tick_get();
}

static bool send_action(const char *action, const char *target, int value)
{
    bool sent = target[0] && wire_touch(action, target, value);
    if(!sent) feedback("请求未发送，请等待同步后再试");
    return sent;
}

static void act(tap_t tap)
{
    if(model.locked) return;
    if(tap.action == WAKE) {
        sleeping = false;
        if(model.online && model.asleep) wire_touch("SETTINGS", "wake", 1);
        redraw();
        return;
    }
    if(!model.online) {
        if(tap.action==TRY_DEMO && !guide) {
            saved_hidden=hidden;
            hidden=false;
            preview=true;
            set_scene(0);
        } else if(tap.action==GUIDE) guide=true;
        else if(tap.action==TO_HOME) guide=false;
        else return;
        redraw();
        return;
    }
    if(preview) {
        int i=current_app();
        if(tap.action==LEAVE_DEMO) cancel_preview();
        else if(tap.action==NEXT_SCENE) set_scene((scene+1)%3);
        else if(tap.action==OPEN_APP && (unsigned)tap.value<(unsigned)model.app_count) {
            app_id=model.apps[tap.value].id;
            page=DETAIL;
        } else if(tap.action==TO_HOME) {
            page=HOME;
            preview_at=lv_tick_get();
        } else if(page==DETAIL && i>=0 && model.apps[i].can_decide &&
                  (tap.action==ALLOW || tap.action==DENY)) {
            wire_app_t *a=&model.apps[i];
            a->permit[0]=0;
            a->can_decide=false;
            strcpy(a->status,tap.action==ALLOW ? "已完成" : "已中断");
            strcpy(a->detail,tap.action==ALLOW ? "模拟允许，未写入文件" : "模拟拒绝，未写入文件");
        } else return;
        redraw();
        return;
    }
    if(sleeping || model.asleep) return;
    int ai = current_app(), ri = current_request();
    const wire_app_t *a = ai>=0 ? &model.apps[ai] : NULL;
    const wire_request_t *q = ri>=0 ? &model.requests[ri] : NULL;
    switch(tap.action) {
    case TO_HOME:
        // A hidden review was not read. Let its detail lease expire instead.
        if(page==DETAIL && a && a->turn[0] && !(hidden && a->stale))
            wire_touch("PAGE",a->target,3);
        page = HOME;
        break;
    case TO_QUEUE: page = QUEUE; break;
    case TO_SETTINGS: page = SETTINGS; break;
    case TO_DIAGNOSTICS: page = DIAGNOSTICS; break;
    case PULSE: pulse = !pulse; break;
    case PRIVACY: hidden = !hidden; break;
    case SLEEP: sleeping = true; break;
    case OPEN_APP:
        if(tap.value >= model.app_count) return;
        app_id = model.apps[tap.value].id;
        page = DETAIL;
        turning=false;
        if(model.apps[tap.value].turn[0]) {
            wire_touch("PAGE",model.apps[tap.value].target,2);
            pin_at=lv_tick_get();
        }
        break;
    case NEXT_APP:
        if(a && a->count>1 && send_action("PAGE", a->target, 1)) {
            turning=true;
            turn_at=lv_tick_get();
        }
        return;
    case FOCUS_APP:
        if(a && !model.demo && !a->stale && send_action("FOCUS_SESSION", a->target, 0))
            feedback("已请求电脑切换");
        return;
    case NEXT_QUEUE:
        send_action("PAGE", "queue", 1);
        return;
    case NEXT_REQUEST:
    case OPEN_REQUEST: {
        int idx = tap.value;
        if(tap.action == NEXT_REQUEST) {
            if(!q) return;
            idx = ri;
            do idx = (idx+1) % model.request_count; while(idx != ri && review(&model.requests[idx]));
            if(idx == ri) return;
        }
        if(idx>=model.request_count || review(&model.requests[idx])) return;
        const char *target = model.requests[idx].target;
        if(!send_action("PAGE", target, 0)) return;
        snprintf(request_id, sizeof(request_id), "%s", target);
        page = REQUEST;
        break;
    }
    case FOCUS_REQUEST:
        if(q && !review(q) && !model.demo && eq(model.selected,request_id) &&
           send_action("FOCUS_APP", request_id, 0)) feedback("已请求电脑切换");
        return;
    case ALLOW:
    case DENY:
    case CHOOSE:
        if(page == DETAIL) {
            if(tap.action == CHOOSE || !a || a->stale || hidden || !model.demo ||
               !a->can_decide || !a->permit[0]) return;
            if(send_action("REQUEST_ACTION", a->permit, tap.value)) feedback("已发送，等待同步");
            return;
        }
        if(!q || hidden || !model.demo || review(q) || !eq(model.selected,request_id)) return;
        if(tap.action == CHOOSE) {
            if(!input(q) || tap.value<1 || tap.value>model.option_count) return;
        } else if(!eq(q->kind,"approval")) return;
        if(!send_action("REQUEST_ACTION", request_id, tap.value)) return;
        page = QUEUE;
        break;
    default: return;
    }
    redraw();
}

void ui_init(void)
{
    fps_start = lv_tick_get();
    frame_count = 0;
    lamp_origin = fps_start;
    lamp_slot = UINT32_MAX;
    lamp_timer = lv_timer_create(update_lamps, 1000 / LAMP_FPS, NULL);
    canvas = lv_screen_active();
    lv_obj_remove_style_all(canvas);
    lv_obj_remove_flag(canvas, LV_OBJ_FLAG_SCROLLABLE);
    lv_obj_set_style_bg_opa(canvas, LV_OPA_COVER, 0);
    redraw();
}

static void timer_text(lv_obj_t *o, const char *value)
{
    if(o && !eq(lv_label_get_text(o), value)) lv_label_set_text(o, value);
}

static bool same_steps(const char *a, const char *b)
{
    bool steps_a=!strncmp(a,"steps\n",6), steps_b=!strncmp(b,"steps\n",6);
    if(!steps_a || !steps_b) return steps_a==steps_b;
    /* The detail renderer stops at the legacy space-prefixed stats line. */
    const char *x=strstr(a,"\n "), *y=strstr(b,"\n ");
    size_t n=x ? (size_t)(x-a) : strlen(a);
    return n==(y ? (size_t)(y-b) : strlen(b)) && !memcmp(a,b,n);
}

/* Stage only text that can be refreshed in place. The full comparison below
 * still checks every layout, target, request, turn, step and status change.
 * Never preserve a pending gesture by treating its revision as telemetry. */
static bool stage_stats(const wire_view_t *view, int ai)
{
    if((page!=HOME && page!=DETAIL) || pressed || pending.action || deferred_home ||
       sleeping || model.locked || model.asleep || model.rev==view->rev ||
       !model.app_count || model.app_count!=view->app_count) return false;
    model.rev=view->rev;
    for(int i=0; i<model.app_count; ++i) {
        wire_app_t *a=&model.apps[i];
        const wire_app_t *b=&view->apps[i];
        if(!a->stats || a->stale || a->permit[0]) continue;
        bool visible=page==DETAIL ? i==ai : model.app_count==1;
        if(visible && (!!a->tools[0]!=!!b->tools[0] || !!a->tokens[0]!=!!b->tokens[0] ||
           (page==DETAIL && !!a->model[0]!=!!b->model[0]))) continue;
        memcpy(a->tools,b->tools,sizeof(a->tools));
        memcpy(a->tokens,b->tokens,sizeof(a->tokens));
        memcpy(a->model,b->model,sizeof(a->model));
        /* With separate statistics, the summary suffix is not drawn. */
        if(page==HOME || !visible || same_steps(a->detail,b->detail))
            memcpy(a->detail,b->detail,sizeof(a->detail));
    }
    return true;
}

static void refresh_stats(int ai)
{
    if(page==HOME) {
        char buf[96];
        if(stat_text[0]) {
            snprintf(buf,sizeof(buf),"工具调用    %s",model.apps[0].tools);
            timer_text(stat_text[0],buf);
        }
        if(stat_text[1]) {
            snprintf(buf,sizeof(buf),"Token    %s",model.apps[0].tokens);
            timer_text(stat_text[1],buf);
        }
    } else if(ai>=0) {
        timer_text(stat_text[0],model.apps[ai].tools);
        timer_text(stat_text[1],model.apps[ai].tokens);
        timer_text(stat_text[2],model.apps[ai].model);
    }
}

static void show_result(void)
{
    if(!result_live || sleeping || lv_tick_elaps(result_at)>=2100 ||
       !model.focus_code || model.focus_code>6) return;
    int i=current_app();
    if((page==DETAIL && i>=0 && eq(model.apps[i].target,model.focus_target)) ||
       (page==REQUEST && eq(request_id,model.focus_target))) {
        feedback(results[model.focus_code]);
        notice_at=result_at;
    }
}

// Keep a single read-only HOME hit area alive through telemetry updates.
// A released click can still be waiting for ui_tick when a new frame arrives.
static bool keep_home_tap(const wire_view_t *view)
{
    if(page!=HOME || model.demo || sleeping || model.locked || model.asleep ||
       (pressed && pending.action) || lv_tick_elaps(pressed_at)>2000 ||
       model.app_count!=view->app_count || model.pending!=view->pending ||
       model.waiting!=view->waiting || model.review!=view->review ||
       model.high!=view->high || !eq(model.selected,view->selected)) return false;
    tap_t tap=pressed ? pressing : pending;
    if(tap.action!=OPEN_APP || (unsigned)tap.value>=(unsigned)view->app_count) return false;
    for(int k=0;k<view->app_count;k++)
        if(model.apps[k].id!=view->apps[k].id) return false;
    const wire_app_t *a=&model.apps[tap.value], *b=&view->apps[tap.value];
    return a->pin_epoch && a->pin_epoch==b->pin_epoch &&
        wire_pin_eligible(a) && wire_pin_eligible(b) &&
        eq(a->target,b->target) && eq(a->turn,b->turn) &&
        a->count==b->count && a->index==b->index;
}

void ui_render(const wire_view_t *view)
{
    if(preview || guide) cancel_preview();
    if(view && model.online && model.asleep && view->online && view->asleep &&
       !view->locked && view->connection == model.connection && view->rev == model.rev) return;
    if(!view || !view->online || view->locked || view->asleep ||
       (unsigned)view->app_count>5 || (unsigned)view->request_count>4 || (unsigned)view->option_count>4) {
        result_live=false;
        memset(&model, 0, sizeof(model));
        if(view) {
            model.online = view->online && (view->locked || view->asleep);
            model.locked = view->locked;
            model.asleep = view->asleep;
            model.rev = view->rev;
            model.connection = view->connection;
        }
        sleeping = false;
        memset(request_id, 0, sizeof(request_id));
        page = HOME;
        redraw();
        return;
    }
    bool same_link=model.online && model.connection==view->connection && model.demo==view->demo;
    bool changed=view->focus_id!=model.focus_id || !same_link;
    if(changed) {
        result_live=same_link && !view->demo && view->focus_id;
        result_at=lv_tick_get();
    }
    model.focus_id=view->focus_id;
    model.focus_code=view->focus_code;
    memcpy(model.focus_target,view->focus_target,sizeof(model.focus_target));
    /* Wall clock and elapsed fields may advance during a deliberate 1.5 s hold. */
    // Adding/removing the duration moves the other columns.
    bool duration_changed=false;
    int current=current_app();
    if(same_link && page==DETAIL && current>=0 && model.apps[current].turn[0]) {
        for(int k=0;k<view->app_count;k++) {
            if(view->apps[k].id!=app_id) continue;
            if(!eq(model.apps[current].turn,view->apps[k].turn)) {
                if(!turning || lv_tick_elaps(turn_at)>2000 ||
                   view->apps[k].count!=model.apps[current].count ||
                   view->apps[k].index!=model.apps[current].index%model.apps[current].count+1)
                    page=HOME;
                turning=false;
            }
            break;
        }
    }
    if(page==DETAIL && current>=0 && current<view->app_count)
        duration_changed=!!model.apps[current].elapsed[0]!=!!view->apps[current].elapsed[0];
    memcpy(model.clock, view->clock, sizeof(model.clock));
    for(int i=0; i<view->app_count; i++) {
        memcpy(model.apps[i].elapsed, view->apps[i].elapsed, sizeof(model.apps[i].elapsed));
        memcpy(model.apps[i].wait, view->apps[i].wait, sizeof(model.apps[i].wait));
    }
    for(int i=0; i<view->request_count; i++)
        memcpy(model.requests[i].elapsed, view->requests[i].elapsed, sizeof(model.requests[i].elapsed));
    // A detail page has no actionable controls for other apps. Keep its
    // active tap when only another app changes. Never do this for approvals.
    int ai=current_app();
    bool stats=same_link && stage_stats(view,ai);
    if(!duration_changed && same_link && !view->demo && page==DETAIL && ai>=0 &&
       ai<view->app_count && !model.apps[ai].permit[0] && !model.apps[ai].stale &&
       (!pressed || pressing.action==FOCUS_APP) && (!pending.action || pending.action==FOCUS_APP) &&
       !memcmp(&model.apps[ai],&view->apps[ai],sizeof(wire_app_t)) &&
       model.pending==view->pending && model.waiting==view->waiting) {
        memcpy(&model,view,sizeof(model));
    }
    if(!duration_changed && memcmp(&model, view, sizeof(model)) == 0) {
        if(stats) refresh_stats(ai);
        if(changed) show_result();
        timer_text(clock_label, model.clock);
        if(ai>=0) timer_text(wait_label, model.apps[ai].wait);
        for(int i=0; i<model.app_count; i++) timer_text(app_time[i], model.apps[i].elapsed);
        for(int i=0; i<model.request_count; i++) timer_text(request_time[i], model.requests[i].elapsed);
        return;
    }
    if(same_link && keep_home_tap(view)) {
        memcpy(&model,view,sizeof(model));
        deferred_home=true;
        return;
    }
    if(model.demo != view->demo || !model.online || model.connection != view->connection) {
        page = HOME;
        sleeping = false;
        memset(request_id, 0, sizeof(request_id));
    }
    memcpy(&model, view, sizeof(model));
    redraw();
    show_result();
}

void ui_tick(void)
{
    // A short lease freezes the host carousel during a press or a request.
    // Never reuse a page-turn/approval token or prolong a past connection.
    static bool holding;
    static uint32_t sent_at;
    bool multi=false;
    for(int i=0; i<model.app_count; i++) multi |= model.apps[i].count>1;
    int current=current_app();
    bool pinned=page==DETAIL && current>=0 && model.apps[current].turn[0];
    if(pinned && model.online && !model.locked && !model.asleep && lv_tick_elaps(pin_at)>=750) {
        wire_touch("PAGE",model.apps[current].target,2);
        pin_at=lv_tick_get();
    }
    bool deciding=page==DETAIL && !pinned && current>=0;
    bool pause=!preview && multi && model.online && !model.locked && !model.asleep &&
               (pressed || deciding || page==QUEUE || page==REQUEST);
    if(pause && (!holding || lv_tick_elaps(sent_at)>=750)) {
        holding=wire_touch("PAGE","pause",0);
        sent_at=lv_tick_get();
    } else if(!pause) holding=false;
    uint32_t ms = lv_tick_elaps(fps_start);
    if(ms >= 1000) {
        unsigned tenths = (unsigned)(((uint64_t)frame_count*10000 + ms/2)/ms);
        snprintf(rate, sizeof(rate), "%u.%u FPS", tenths/10, tenths%10);
        frame_count = 0;
        fps_start = lv_tick_get();
        timer_text(fps_label, rate);
    }
    if(preview && page==HOME && !pressed && !pending.action && lv_tick_elaps(preview_at)>=8000) {
        set_scene((scene+1)%3);
        redraw();
    }
    if(page == EXITED && lv_tick_elaps(exited_at) >= 3000) {
        page = HOME;
        redraw();
    }
    if(deferred_home && lv_tick_elaps(pressed_at)>2000) redraw();
    if(pending.action) {
        tap_t tap = pending;
        pending = (tap_t){0};
        act(tap);
    }
    if(deferred_home && !pressed) redraw();
    if(notice && lv_tick_elaps(notice_at) >= 2100) {
        lv_obj_delete(notice);
        notice = NULL;
    }
    if(hold_bar) {
        uint32_t age = pressed == allow_button ? lv_tick_elaps(pressed_at) : 0;
        lv_obj_set_width(hold_bar, age>=1500 ? 248 : (int)(1+age*247/1500));
    }
}
