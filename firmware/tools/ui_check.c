/* Standalone LVGL 9.2 host test. No desktop, serial port or physical screen. */
#include "ui.c"
#include <stdlib.h>

#define CHECK(c) do { if(!(c)) { fprintf(stderr, "Failed at line %d: %s\n", __LINE__, #c); exit(1); } } while(0)

static int pauses, sends, last_value, flushes;
static bool lamps_only;
static char last_action[48], last_target[48];
static uint16_t pixels[480][800], buf[40][800];
static wire_view_t frame;

bool wire_touch(const char *action, const char *target, int value)
{
    if(!strcmp(action,"PAGE") && !strcmp(target,"pause") && value==0) {
        pauses++;
        return true;
    }
    sends++;
    snprintf(last_action, sizeof(last_action), "%s", action);
    snprintf(last_target, sizeof(last_target), "%s", target);
    last_value = value;
    return true;
}

static void flush(lv_display_t *disp, const lv_area_t *a, uint8_t *data)
{
    CHECK(a->x1>=0 && a->y1>=0 && a->x2<800 && a->y2<480);
    if(lamps_only) {
        bool local=false;
        for(int i=0;i<lamp_count;i++) {
            lv_area_t r;
            lv_obj_get_coords(lamps[i], &r);
            /* LVGL 9.2 can round the right/bottom edge out by one pixel. */
            if(a->x1>=r.x1 && a->x2<=r.x2+1 && a->y1>=r.y1 && a->y2<=r.y2+1)
                local=true;
        }
        if(!local) fprintf(stderr,"Dirty area [%d,%d]-[%d,%d], slot %u\n",
                           a->x1,a->y1,a->x2,a->y2,(unsigned)lamp_slot);
        CHECK(local);
    }
    int bytes = 2*(a->x2-a->x1+1);
    for(int y=a->y1; y<=a->y2; y++, data+=bytes)
        memcpy(&pixels[y][a->x1], data, bytes);
    flushes++;
    if(lv_display_flush_is_last(disp)) ui_frame_done();
    lv_display_flush_ready(disp);
}

static void refresh(void)
{
    ui_tick();
    lv_refr_now(NULL);
}

static void render(void)
{
    ui_render(&frame);
    refresh();
}

static void capture(const char *file)
{
    FILE *out=fopen(file, "wb");
    CHECK(out && fwrite(pixels, 1, sizeof(pixels), out)==sizeof(pixels));
    CHECK(fclose(out)==0);
}

static lv_obj_t *press(int x, int y)
{
    lv_point_t p = {x,y};
    lv_obj_t *o = lv_indev_search_obj(canvas, &p);
    if(!o || o==canvas) fprintf(stderr,"No target at %d,%d on page %d, rev %lu, sends %d\n",
                               x,y,page,(unsigned long)model.rev,sends);
    CHECK(o && o != canvas);
    lv_obj_send_event(o, LV_EVENT_PRESSED, NULL);
    CHECK(pressed == o);
    return o;
}

static void click(int x, int y)
{
    lv_obj_send_event(press(x,y), LV_EVENT_CLICKED, NULL);
    refresh();
}

static int varied(int x0, int y0, int w, int h)
{
    int n = 0;
    for(int y=y0; y<y0+h; y++) for(int x=x0; x<x0+w; x++)
        n += pixels[y][x] != pixels[y0][x0];
    return n;
}

static void advance_lamps(unsigned ms)
{
    for(unsigned i=0;i<ms;i++) {
        lv_tick_inc(1);
        lv_timer_handler();
    }
}

static void check_lamps(void)
{
    CHECK(lamp_timer && lv_timer_get_paused(lamp_timer));
    const char *states[]={"空闲中","执行中","思考中","生成中","已完成"};
    frame=(wire_view_t){.online=true,.demo=true,.connection=1,.rev=1,.app_count=5};
    for(int i=0;i<5;i++) {
        frame.apps[i]=(wire_app_t){.id=i,.count=1,.index=1};
        strcpy(frame.apps[i].status,states[i]);
    }
    render();
    CHECK(lamp_count==4 && !lv_timer_get_paused(lamp_timer));
    CHECK(lv_tick_get()==lamp_origin && lamp_slot==0);
    const uint16_t green=lv_color_to_u16(lv_color_hex(GREEN));
    const uint16_t blue=lv_color_to_u16(lv_color_hex(BLUE));
    uint32_t start=ui_demo_lamp_frames(), frames=frame_count;
    uint16_t dim=pixels[86][478];
    CHECK(dim!=green && pixels[368][478]==green);
    lamps_only=true;
    for(unsigned step=1;step<=300;step++) {
        unsigned delay=step%3 ? 33 : 34;
        advance_lamps(delay-1);
        CHECK(ui_demo_lamp_frames()==start+step-1);
        advance_lamps(1);
        CHECK(ui_demo_lamp_frames()==start+step && frame_count==frames+step);
        unsigned phase=step%60, expected=100+(phase<=30 ? phase : 60-phase)*155/30;
        for(int i=0;i<4;i++)
            CHECK(lv_obj_get_style_bg_opa(lamps[i],0)==expected);
        CHECK(pixels[368][478]==green);
        if(phase==30) CHECK(pixels[86][478]==green && pixels[146][478]==blue);
        if(phase==0) CHECK(pixels[86][478]==dim);
    }
    lamps_only=false;
    CHECK(lv_tick_elaps(lamp_origin)==0);
    // Real incoming changes rebuild the page. Do not restart the fade.
    advance_lamps(467);
    uint16_t saved=pixels[86][478];
    frame.rev++;
    strcpy(frame.apps[1].detail,"steps\n+完成\n*执行\n-稍后");
    render();
    CHECK(pixels[86][478]==saved && lamp_slot==14);
    lv_obj_t *finger=press(150,145);
    advance_lamps(250);
    CHECK(pressed==finger && lamp_slot==21);
    lv_obj_send_event(finger,LV_EVENT_CLICKED,NULL);
    refresh();
    CHECK(page==DETAIL && lamp_count==2 && lamp_slot==21);
    lamps_only=true;
    advance_lamps(283);
    CHECK(pixels[269][45]==green && pixels[315][45]==blue && pixels[138][161]==blue);
    CHECK(pixels[361][45]==lv_color_to_u16(lv_color_hex(BG)));
    advance_lamps(500);
    CHECK(pixels[269][45]==green && pixels[315][45]!=blue && pixels[315][45]==pixels[138][161]);
    lamps_only=false;
    strcpy(frame.apps[1].detail,"steps\n*a\n*b\n*c\n*d\n*e");
    render();
    CHECK(lamp_count==6);
    advance_lamps(100);
    for(int i=0;i<6;i++) CHECK(lv_obj_get_style_bg_opa(lamps[i],0)==162);
    click(50,30);
    click(700,450);
    CHECK(page==SETTINGS && lv_timer_get_paused(lamp_timer));
    click(100,120);
    click(50,30);
    CHECK(!pulse && !lamp_count && lv_timer_get_paused(lamp_timer));
    frames=frame_count;
    advance_lamps(250);
    CHECK(frame_count==frames && pixels[86][478]==green && pixels[146][478]==blue);
    click(700,450);
    click(100,120);
    click(50,30);
    CHECK(pulse && lamp_count==4 && !lv_timer_get_paused(lamp_timer));
    for(int i=0;i<3;i++) {
        frame.locked=i==0;
        frame.asleep=i==1;
        frame.online=i!=2;
        render();
        CHECK(!lamp_count && lv_timer_get_paused(lamp_timer));
        advance_lamps(125);
        frame.online=true;
        frame.locked=frame.asleep=false;
        render();
        CHECK(lamp_count==4 && !lv_timer_get_paused(lamp_timer));
    }
    // Simulate a stalled handler followed by the 32-bit tick rollover.
    lv_tick_inc(UINT32_MAX-20-lv_tick_get());
    lamp_origin=lv_tick_get()-500;
    lv_timer_handler();
    CHECK(lamp_slot==15);
    start=ui_demo_lamp_frames();
    advance_lamps(2000);
    CHECK(lamp_slot==15 && ui_demo_lamp_frames()==start+60);
    const char *steady[]={"已完成","待审批","待确认","待复核","高危操作","执行失败",
                          "未更新进度","等待输入","读取异常","重试中","已中断"};
    frame.app_count=1;
    for(unsigned i=0;i<sizeof(steady)/sizeof(steady[0]);i++) {
        strcpy(frame.apps[0].status,steady[i]);
        render();
        CHECK(!lamp_count && lv_timer_get_paused(lamp_timer));
        CHECK(pixels[132][478]==lv_color_to_u16(lv_color_hex(accent(steady[i]))));
    }
    frame=(wire_view_t){0};
    render();
    printf("Lamp cadence OK: 300 frames / 10000 ms, 60 per cycle, lamp rectangles only; rollover OK\n");
}

static void check_stats_repaints(void)
{
    frame=(wire_view_t){.online=true,.demo=true,.connection=7,.rev=1,.app_count=5};
    for(int i=0;i<5;i++) {
        frame.apps[i]=(wire_app_t){.id=i,.count=1,.index=1,.status="执行中",.stats=true,
                                    .tools="0 次",.tokens="10",.model="test"};
    }
    render();
    CHECK(lamp_count==5 && !stat_text[0]);
    uint32_t start=ui_demo_lamp_frames();
    lamps_only=true;
    for(int t=1;t<=16;t++) {
        advance_lamps(500);
        frame.rev++;
        for(int i=0;i<5;i++) {
            snprintf(frame.apps[i].tools,sizeof(frame.apps[i].tools),"%d 次",t);
            snprintf(frame.apps[i].detail,sizeof(frame.apps[i].detail),"工具调用 %d",t);
        }
        int before=flushes;
        ui_render(&frame);
        lv_refr_now(NULL);
        CHECK(flushes==before && !memcmp(&model,&frame,sizeof(frame)));
    }
    lamps_only=false;
    CHECK(ui_demo_lamp_frames()==start+240);
    click(150,80);
    CHECK(page==DETAIL && eq(lv_label_get_text(stat_text[0]),"16 次"));
    strcpy(frame.apps[0].detail,"steps\n+完成\n*运行\n 工具调用 16");
    frame.rev++;
    render();
    CHECK(lamp_count==2);
    lv_obj_t *dot=lamps[1];
    frame.rev++;
    strcpy(frame.apps[0].detail,"steps\n+完成\n*运行\n 工具调用 17");
    strcpy(frame.apps[0].tools,"17 次");
    strcpy(frame.apps[0].model,"other");
    strcpy(frame.apps[0].tokens,"100");
    render();
    CHECK(dot==lamps[1] && eq(lv_label_get_text(stat_text[0]),"17 次") &&
          eq(lv_label_get_text(stat_text[1]),"100") && eq(lv_label_get_text(stat_text[2]),"other"));
    frame.rev++;
    strcpy(frame.apps[0].detail,"steps\n+完成\n+运行\n 新统计");
    frame.apps[0].tools[0]=0;
    render();
    CHECK(lamp_count==1 && !stat_text[0] && stat_text[1]);
    click(50,30);
    frame.rev++;
    frame.app_count=1;
    strcpy(frame.apps[0].tools,"18 次");
    render();
    CHECK(lamp_count==1 && stat_text[0] && stat_text[1] && !stat_text[2]);
    dot=lamps[0];
    frame.rev++;
    strcpy(frame.apps[0].tools,"19 次");
    strcpy(frame.apps[0].tokens,"200");
    render();
    CHECK(dot==lamps[0] && eq(lv_label_get_text(stat_text[0]),"工具调用    19 次") &&
          eq(lv_label_get_text(stat_text[1]),"Token    200"));
    hidden=true;
    redraw();
    frame.rev++;
    strcpy(frame.apps[0].tools,"20 次");
    render();
    CHECK(!stat_text[0] && !stat_text[1] && !varied(48,362,300,26));
    hidden=false;
    frame=(wire_view_t){0};
    render();
    printf("Stats refresh OK: 16 five-card snapshots / 8000 ms, 240 lamp frames, latest detail and privacy OK\n");
}

static void check_home_taps(void)
{
    const wire_app_t normal={.id=0,.index=1,.count=2,.status="执行中",.title="正在工作中",
        .target="active",.turn="round",.pin_epoch=42,.stats=true};
    frame=(wire_view_t){.online=true,.connection=21,.rev=31,.app_count=2};
    frame.apps[0]=normal;
    frame.apps[1]=(wire_app_t){.id=1,.index=1,.count=1,.status="执行中",.target="other",.turn="else"};
    render();
    int first=sends;
    lv_obj_t *finger=press(160,100);
    frame.rev++;
    strcpy(frame.apps[0].title,"正在调用工具");
    strcpy(frame.apps[0].tools,"20 次");
    render();
    CHECK(pressed==finger && deferred_home && sends==first);
    lv_obj_send_event(finger,LV_EVENT_CLICKED,NULL);
    CHECK(!pressed && pending.action==OPEN_APP);
    frame.rev++;
    strcpy(frame.apps[0].tokens,"3582");
    strcpy(frame.apps[1].model,"new");
    ui_render(&frame);
    CHECK(pending.action==OPEN_APP && page==HOME);
    refresh();
    CHECK(page==DETAIL && !deferred_home && eq(model.apps[0].tokens,"3582"));
    CHECK(sends==first+1 && eq(last_action,"PAGE") && last_value==2 && eq(last_target,"active"));
    lv_tick_inc(749); refresh();
    CHECK(sends==first+1);
    lv_tick_inc(1); refresh();
    CHECK(sends==first+2 && last_value==2);
    // A pending page turn/close cannot be moved to a different revision.
    for(int k=0;k<2;k++) {
        lv_obj_send_event(press(k ? 50 : 730,30),LV_EVENT_CLICKED,NULL);
        frame.rev++;
        frame.apps[1].step++;
        render();
        CHECK(page==DETAIL && !pending.action && sends==first+2);
    }
    click(50,30);
    CHECK(page==HOME && last_value==3);
    first=sends;
    finger=press(160,100);
    frame.rev++;
    strcpy(frame.apps[0].tokens,"7000");
    render();
    CHECK(deferred_home && finger==pressed);
    lv_obj_send_event(finger,LV_EVENT_PRESS_LOST,NULL);
    refresh();
    CHECK(!deferred_home && page==HOME && !pressed && sends==first);
    press(160,100);
    frame.rev++;
    render();
    lv_tick_inc(2001); refresh();
    CHECK(page==HOME && !pressed && !deferred_home && sends==first);
    wire_view_t saved=frame;
    for(int released=0;released<=1;released++) {
        for(int k=0;k<14;k++) {
            frame=saved;
            render();
            finger=press(160,100);
            if(released) lv_obj_send_event(finger,LV_EVENT_CLICKED,NULL);
            frame.rev++;
            switch(k) {
            case 0: strcpy(frame.apps[0].turn,"new_turn"); break;
            case 1: strcpy(frame.apps[0].target,"new_target"); break;
            case 2: frame.connection++; break;
            case 3: frame.app_count=1; break;
            case 4: frame.locked=true; break;
            case 5: frame.online=false; break;
            case 6: frame.asleep=true; break;
            case 7: frame.demo=true; break;
            case 8: strcpy(frame.apps[0].status,"等待输入"); break;
            case 9: strcpy(frame.apps[0].permit,"new_permit"); break;
            case 10: frame.apps[0].stale=true; break;
            case 11: frame.apps[0].pin_epoch++; break;
            case 12: frame.apps[0].index=2; break;
            case 13: frame.pending++; break;
            }
            render();
            CHECK(page==HOME && !pressed && !pending.action && sends==first && !deferred_home);
        }
    }
    frame=saved;
    frame.apps[0].stale=true;
    frame.apps[0].pin_epoch=0;
    strcpy(frame.apps[0].status,"待复核");
    hidden=true;
    render();
    click(160,100);
    CHECK(page==DETAIL && last_value==2);
    first=sends;
    click(50,30);
    CHECK(page==HOME && sends==first);
    hidden=false;
    redraw();
    refresh();
    click(160,100);
    click(50,30);
    CHECK(page==HOME && last_value==3 && sends==first+2);
    frame=(wire_view_t){0};
    render();
}

int main(void)
{
    lv_init();
    lv_display_t *disp = lv_display_create(800,480);
    lv_display_set_buffers(disp,buf,NULL,sizeof(buf),LV_DISPLAY_RENDER_MODE_PARTIAL);
    lv_display_set_flush_cb(disp,flush);
    ui_init();
    check_lamps();
    check_stats_repaints();
    check_home_taps();
    render();
    capture("waiting.rgb565");
    CHECK(flushes && varied(0,250,800,29)>100);
    int old_sends=sends, old_pause=pauses;
    click(538,371); CHECK(guide);
    capture("guide.rgb565");
    click(58,27); CHECK(!guide);
    hidden=true;
    click(255,371); CHECK(preview && !hidden && model.app_count==5);
    capture("overview.rgb565");
    click(315,83); CHECK(page==DETAIL && current_app()==0);
    capture("progress.rgb565");
    lv_tick_inc(8500); refresh(); CHECK(page==DETAIL && scene==0);
    click(54,25); click(392,455); CHECK(scene==1 && model.app_count==1);
    capture("solo.rgb565");
    lv_tick_inc(8500); refresh(); CHECK(scene==2 && eq(model.apps[0].status,"已完成"));
    capture("done.rgb565");
    click(291,230); CHECK(page==DETAIL && current_app()==2);
    capture("confirm.rgb565");
    click(130,424); CHECK(eq(model.apps[2].status,"已完成"));
    click(60,29); click(645,450); CHECK(!preview && !model.online && hidden);
    hidden=false;
    click(240,367); click(291,230); click(530,422);
    CHECK(eq(model.apps[2].status,"已中断"));
    click(56,24); click(287,230);
    lv_obj_send_event(press(52,27),LV_EVENT_CLICKED,NULL);
    frame.online=true; render();
    CHECK(!preview && page==HOME && !model.demo && !pending.action);
    frame.online=false; render(); CHECK(!model.online && !preview);
    click(238,370); frame.online=frame.locked=true; render();
    CHECK(model.locked && !preview && page==HOME);
    frame=(wire_view_t){0}; render();
    CHECK(sends==old_sends && pauses==old_pause);
    printf("Offline demo OK: guide, 3 scenes, details, allow/deny, exit, privacy, preemption, zero writes\n");

    frame.online = true;
    strcpy(frame.clock, "12:34:56");
    strcpy(frame.zone, "UTC+08:00");
    strcpy(frame.date, "2026-12-15  星期二");
    render();
    capture("idle.rgb565");
    CHECK(lv_text_get_width("连接正常",strlen("连接正常"),&small,0)<=90);
    bool connected_label=false;
    for(uint32_t k=0;k<lv_obj_get_child_count(canvas);k++) {
        lv_obj_t *child=lv_obj_get_child(canvas,k);
        if(lv_obj_check_type(child,&lv_label_class) && eq(lv_label_get_text(child),"连接正常")) {
            CHECK(lv_obj_get_x(child)==164 && lv_obj_get_width(child)==90);
            CHECK(lv_color_to_u16(lv_obj_get_style_text_color(child,0))==lv_color_to_u16(lv_color_hex(TEAL)));
            connected_label=true;
        }
    }
    CHECK(connected_label);
    CHECK(page==HOME && varied(0,160,800,92)>100);
    for(int i=0; i<5; i++) {
        frame.app_count = i+1;
        frame.apps[i] = (wire_app_t){ .id=i, .status="执行中", .title="开发桌面监控程序",
            .step=2, .done=1, .total=5, .index=1, .count=2, .target="app1" };
        render();
        int mid = i==0 ? 136 : 52+(370/(i+1)-6)/2;
        int size = icons[5-i][0].header.w;
        CHECK(lamp_count==i+1 && varied(32,mid-size/2,size,size)>25);
    }
    frame.app_count=1;
    wire_app_t saved=frame.apps[0];
    const char *status_test[] = {"未更新进度", "空闲中"};
    const uint32_t colors[] = {YELLOW, GREEN};
    for(int k=0; k<2; k++) {
        frame.apps[0]=(wire_app_t){.id=2, .count=1, .index=1, .stats=true, .stale=k==0};
        strcpy(frame.apps[0].status,status_test[k]);
        render();
        uint16_t color=lv_color_to_u16(lv_color_hex(colors[k]));
        if(k) {
            CHECK(lamp_count==1 && varied(495,218,120,30)>75);
            CHECK(!varied(48,350,680,30));
        } else CHECK(!lamp_count && pixels[132][478]==color && varied(495,118,120,30)>75);
        CHECK(lv_text_get_width(status_test[k],strlen(status_test[k]),&body,0)<=120);
        click(200,110);
        CHECK(page==DETAIL && (k ? lamp_count==1 : pixels[138][161]==color) && !allow_button);
        CHECK(!varied(32,172,738,58));
        click(50,30);
    }
    frame.apps[0]=(wire_app_t){.id=0,.count=1,.index=1,.target="single",
        .status="执行中",.title="正在工作中",.stats=true,.elapsed="00:25",
        .tools="2 次",.tokens="128,341,248",.model="gpt-6.3-astra",.source="Codex · JSONL",
        .detail="工具调用 2 次  ·  用量 128,341,248  ·  gpt-6.3-astra"};
    render();
    CHECK(varied(48,362,300,26)>60 && varied(400,362,348,26)>60);
    capture("single466.rgb565");
    click(200,110);
    CHECK(page==DETAIL);
    for(int k=0;k<4;k++) {
        CHECK(varied(32+190*k,176,174,22)>40);
        CHECK(varied(32+190*k,202,174,26)>40);
    }
    CHECK(varied(40,324,720,26)>80 && varied(40,373,720,22)>60);
    CHECK(!varied(35,253,720,50));
    capture("stats466.rgb565");
    strcpy(frame.apps[0].elapsed,"00:26");
    render();
    CHECK(app_time[0] && eq(lv_label_get_text(app_time[0]),"00:26"));
    frame.apps[0].elapsed[0]=0;
    render();
    CHECK(!app_time[0] && !varied(602,172,170,58));
    hidden=true;
    redraw();
    refresh();
    CHECK(!varied(32,172,738,58) && !varied(40,373,720,22));
    hidden=false;
    click(50,30);
    frame.apps[0]=saved;
    frame.app_count=5;
    frame.demo=true;
    frame.pending=1;
    frame.waiting=1;
    const char *states[]={"执行中","待审批","等待输入","已完成","空闲中"};
    const char *titles[]={"开发桌面监控程序","更新配置文件","选择输出格式","分析项目文件",""};
    for(int i=0; i<5; i++) {
        strcpy(frame.apps[i].status,states[i]);
        strcpy(frame.apps[i].title,titles[i]);
        if(i) frame.apps[i].count=1;
        if(i==3) frame.apps[i].step=frame.apps[i].done=5;
        if(i==4) frame.apps[i].total=frame.apps[i].step=frame.apps[i].done=0;
        else strcpy(frame.apps[i].elapsed,"03:26");
    }
    strcpy(frame.apps[0].detail,"steps\n+读取项目结构\n*编写通信模块\n-测试程序功能\n-生成最终结果\n 工具调用 16 次");
    render();
    frame_count=0;
    fps_start=lv_tick_get();
    for(int i=0;i<12;i++) ui_frame_done();
    lv_tick_inc(1000);
    refresh();
    CHECK(fps_label && eq(lv_label_get_text(fps_label),"12.0 FPS"));
    CHECK(varied(374,14,90,25)>40);
    capture("fps466.rgb565");
    click(60,80);
    capture("detail.rgb565");
    CHECK(!frame.apps[0].stats);
    frame.apps[0].stats=true;
    strcpy(frame.apps[0].tools,"16 次");
    strcpy(frame.apps[0].tokens,"123,456");
    strcpy(frame.apps[0].model,"test");
    render();
    CHECK(varied(222,202,174,26)>40 && !varied(70,442,660,26));
    capture("steps466.rgb565");
    CHECK(!allow_button && !wait_label);
    wire_app_t normal=frame.apps[0];
    wire_app_t *card=&frame.apps[0];
    strcpy(card->status,"高危操作");
    strcpy(card->detail,"批量删除旧归档，仅用于测试长按确认。");
    strcpy(card->permit,"inline1");
    strcpy(card->wait,"00:36");
    card->can_decide=card->danger=true;
    render();
    CHECK(page==DETAIL && wait_label && hold_bar && allow_button);
    capture("inline466.rgb565");
    int before=sends;
    lv_obj_t *finger=press(130,430);
    lv_tick_inc(1499);
    lv_obj_send_event(finger,LV_EVENT_CLICKED,NULL);
    refresh();
    CHECK(sends==before);
    finger=press(130,430);
    lv_tick_inc(1501);
    lv_obj_send_event(finger,LV_EVENT_PRESS_LOST,NULL);
    lv_obj_send_event(finger,LV_EVENT_CLICKED,NULL);
    refresh();
    CHECK(sends==before);
    finger=press(130,430);
    int before_hold=pauses;
    lv_tick_inc(751);
    strcpy(card->wait,"00:38");
    render();
    CHECK(pauses==before_hold+1);
    CHECK(finger==pressed && eq(lv_label_get_text(wait_label),"00:38"));
    lv_tick_inc(1500);
    lv_obj_send_event(finger,LV_EVENT_CLICKED,NULL);
    refresh();
    CHECK(page==DETAIL && sends==before+1 && last_value==1 && eq(last_target,"inline1") && eq(last_action,"REQUEST_ACTION"));
    press(510,430);
    strcpy(card->permit,"inline2");
    render();
    CHECK(!pressed && sends==before+1);
    click(510,430);
    CHECK(page==DETAIL && last_value==0 && eq(last_target,"inline2"));
    hidden=true; redraw(); refresh();
    CHECK(!allow_button);
    hidden=false;
    frame.apps[0]=normal;
    render();
    CHECK(!allow_button && !wait_label);
    click(50,30);
    strcpy(card->window,"已最小化");
    strcpy(card->turn,"turn1");
    render();
    click(60,80);
    CHECK(page==DETAIL && last_value==2 && eq(last_target,"app1"));
    CHECK(varied(605,125,160,26)>40);
    lv_tick_inc(5200);
    refresh();
    CHECK(page==DETAIL && last_value==2);
    click(730,30);
    CHECK(last_value==1);
    strcpy(card->turn,"turn2");
    card->index=2;
    render();
    CHECK(page==DETAIL);
    click(50,30);
    CHECK(page==HOME && last_value==3);
    click(60,80);
    strcpy(card->turn,"replacement");
    render();
    CHECK(page==HOME);
    card->turn[0]=0;
    card->index=1;
    frame.demo=false;
    frame.pending=frame.waiting=0;
    render();
    click(60,80);
    CHECK(page==DETAIL);
    click(730,30);
    CHECK(eq(last_action,"PAGE") && eq(last_target,"app1"));
    normal=frame.apps[0];
    strcpy(card->status,"已完成");
    render();
    click(730,30);
    CHECK(eq(last_action,"PAGE") && eq(last_target,"app1") && last_value==1);
    frame.apps[0]=normal;
    strcpy(card->permit,"readonly");
    strcpy(card->status,"待审批");
    strcpy(card->detail,"工具操作");
    strcpy(card->wait,"00:12");
    render();
    CHECK(!allow_button && wait_label);
    capture("live466.rgb565");
    click(410,432);
    CHECK(page==DETAIL && eq(last_action,"FOCUS_SESSION") && eq(last_target,"app1"));
    frame.apps[0]=normal;
    render();
    click(460,400);
    CHECK(eq(last_action,"FOCUS_SESSION"));
    lv_obj_t *held=press(460,400);
    frame.rev++;
    frame.apps[1].step++;
    render();
    CHECK(pressed==held);
    lv_obj_send_event(held,LV_EVENT_CLICKED,NULL);
    refresh();
    strcpy(frame.focus_target,"app1");
    for(int k=1;k<=6;k++) {
        frame.focus_id=frame.focus_code=k;
        render();
        CHECK(notice && eq(lv_label_get_text(notice),results[k]));
    }
    frame.focus_code=frame.focus_id=0;
    render();
    frame.app_count=0;
    render();
    CHECK(page==EXITED);
    lv_tick_inc(2999);
    refresh();
    CHECK(page==EXITED);
    lv_tick_inc(1);
    refresh();
    CHECK(page==HOME);
    frame.request_count=1;
    frame.pending=1;
    frame.requests[0]=(wire_request_t){.kind="approval", .app=2, .target="req1", .title="测试审批"};
    strcpy(frame.selected,"req1");
    frame.high=true;
    render();
    click(400,445);
    CHECK(page==QUEUE);
    click(100,100);
    CHECK(page==REQUEST && !allow_button);
    click(90,430);
    CHECK(eq(last_action,"FOCUS_APP") && eq(last_target,"req1"));
    frame.demo=true;
    render();
    click(400,445);
    click(100,100);
    CHECK(page==REQUEST && allow_button);
    strcpy(frame.detail,"批量删除旧归档，仅用于测试长按确认。");
    strcpy(frame.requests[0].elapsed,"00:36");
    render();
    capture("approval.rgb565");
    int old=sends;
    lv_obj_t *o=press(90,430);
    lv_tick_inc(1499);
    lv_obj_send_event(o,LV_EVENT_CLICKED,NULL);
    refresh();
    CHECK(sends==old);
    o=press(90,430);
    lv_tick_inc(1500);
    lv_obj_send_event(o,LV_EVENT_PRESS_LOST,NULL);
    lv_obj_send_event(o,LV_EVENT_CLICKED,NULL);
    refresh();
    CHECK(sends==old);
    press(90,430);
    frame.rev++;
    render();
    CHECK(!pressed && sends==old);
    o=press(90,430);
    lv_tick_inc(1000);
    strcpy(frame.clock,"12:34:57");
    strcpy(frame.requests[0].elapsed,"00:08");
    render();
    CHECK(pressed==o);
    lv_tick_inc(500);
    lv_obj_send_event(o,LV_EVENT_CLICKED,NULL);
    refresh();
    CHECK(page==QUEUE && sends==old+1 && eq(last_action,"REQUEST_ACTION") && last_value==1);
    frame.high=false;
    strcpy(frame.detail,"请选择本次模拟输出的格式");
    strcpy(frame.requests[0].kind,"input");
    frame.option_count=2;
    strcpy(frame.options[0],"精简摘要");
    strcpy(frame.options[1],"详细说明");
    render();
    click(120,100);
    capture("choice.rgb565");
    click(600,430);
    CHECK(page==QUEUE && eq(last_action,"REQUEST_ACTION") && last_value==2);
    click(50,30);
    click(700,450);
    CHECK(page==SETTINGS);
    lv_obj_t *version_line=lv_obj_get_child(canvas,-1);
    CHECK(eq(lv_label_get_text(version_line),"本机固件版本  V5.98.7"));
    CHECK(lv_obj_get_x(version_line)==28 && lv_obj_get_y(version_line)==439);
    CHECK(lv_obj_get_style_text_font(version_line,LV_PART_MAIN)==&small);
    CHECK(!lv_obj_has_flag(version_line, LV_OBJ_FLAG_CLICKABLE));
    CHECK(varied(28,439,200,22)>90 && !varied(28,462,740,18));
    capture("settings.rgb565");
    click(680,110);
    CHECK(hidden);
    click(660,270);
    CHECK(page==DIAGNOSTICS);
    click(60,30);
    click(100,270);
    CHECK(sleeping && !varied(0,0,800,480));
    click(300,300);
    CHECK(!sleeping);
    frame.asleep=true;
    render();
    click(300,300);
    CHECK(eq(last_action,"SETTINGS") && eq(last_target,"wake"));
    frame.asleep=false;
    render();
    press(700,450);
    frame.connection++;
    render();
    CHECK(!pressed && page==HOME);
    frame.locked=true;
    render();
    CHECK(!varied(0,0,800,480) && !model.request_count);
    frame.locked=false;
    frame.online=false;
    render();
    CHECK(!model.online && varied(0,250,800,29)>100);
    printf("LVGL UI check passed (%d flushes, %d touch intents)\n",flushes,sends);
    return 0;
}
