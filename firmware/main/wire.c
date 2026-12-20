/* AI Monitor v2: one owner for UART and parser. LVGL never blocks on I/O. */
#include "wire.h"
#include "ui.h"
#include "esp_app_desc.h"
#include <inttypes.h>
#include <string.h>
#include <stdio.h>
#include <math.h>
#include "cJSON.h"
#include "driver/uart.h"
#include "freertos/FreeRTOS.h"
#include "freertos/task.h"
#include "freertos/queue.h"
#include "esp_mac.h"
#include "esp_random.h"
#include "esp_timer.h"

#define PORT UART_NUM_0
#define MAX_FRAME 8192
typedef struct {
    char action[20], target[33];
    int value;
    uint32_t rev, generation, pin_epoch;
    int64_t created;
} intent_t;
static QueueHandle_t screens, inputs;
static wire_view_t next;
static uint32_t shown_rev, shown_generation, generation, seq, accepted;
static bool shown, bound;
static char boot[9], link_id[9], device[13], line[MAX_FRAME+2];
static int64_t last_rx, last_ad;
static size_t used;
static bool dropping;
static uint32_t discarded, reason;

// The UART task observes even snapshots overwritten before the UI sees them.
// Breaking a binding invalidates old taps even if the same token comes back.
typedef struct { char target[33], turn[33]; uint32_t epoch, layout; int index, count; } pin_t;
static pin_t active_pin[5];
static uint32_t epoch_counter;
// Written and consumed only under the LVGL lock.
static struct { char target[33]; uint32_t epoch; } visible_pin[5];

static void track_pins(wire_view_t *view)
{
    unsigned mask=0;
    // Each app id occupies three bits. A layout change breaks every old pin.
    uint32_t layout=0;
    for(int k=0; k<view->app_count; ++k)
        layout=(layout<<3)|(uint32_t)(view->apps[k].id+1);
    for(int k=0; k<view->app_count; ++k) {
        wire_app_t *a=&view->apps[k];
        a->pin_epoch=0;
        if(view->demo || view->asleep || !wire_pin_eligible(a)) continue;
        int matches=0;
        for(int j=0; j<view->app_count; ++j)
            matches+=!strcmp(a->target,view->apps[j].target);
        if(matches!=1) continue;
        pin_t *p=&active_pin[a->id];
        mask|=1u<<a->id;
        if(!p->epoch || p->layout!=layout || p->count!=a->count || p->index!=a->index ||
           strcmp(p->target,a->target) || strcmp(p->turn,a->turn)) {
            strcpy(p->target,a->target);
            strcpy(p->turn,a->turn);
            p->layout=layout;
            p->count=a->count;
            p->index=a->index;
            if(!++epoch_counter) ++epoch_counter;
            p->epoch=epoch_counter;
        }
        a->pin_epoch=p->epoch;
    }
    for(int id=0; id<5; ++id) if(!(mask&(1u<<id))) active_pin[id].epoch=0;
}

// Only a live, unchanged navigation token may survive unrelated updates.
// Never translate an approval, option, page turn or wake to a new revision.
static int reject_reason(const intent_t *i, int64_t now)
{
    if (!bound || i->generation!=generation || next.locked) return 1;
    if (now-i->created>2000) return 2;
    if (i->rev==next.rev) return 0;
    if (next.demo || next.asleep) return 3;
    if (i->value==2 && !strcmp(i->action,"PAGE")) {
        if(!i->pin_epoch) return 3;
        for(int k=0; k<next.app_count; k++) {
            const wire_app_t *a=&next.apps[k];
            if(a->pin_epoch==i->pin_epoch && wire_pin_eligible(a) &&
               !strcmp(a->target,i->target)) return 0;
        }
        return 4;
    }
    if (i->value!=0) return 3;
    if (!strcmp(i->action,"FOCUS_SESSION")) {
        for (int k=0; k<next.app_count; k++)
            if (!next.apps[k].stale && !strcmp(next.apps[k].target,i->target)) return 0;
    } else if (!strcmp(i->action,"FOCUS_APP")) {
        if (*i->target && !strcmp(next.selected,i->target)) return 0;
    } else return 3;
    return 4;
}

static bool safe(const char *s, size_t max)
{
    if (!s || strlen(s)>max) return false;
    for (; *s; s++)
        if (!((*s>='a' && *s<='z') || (*s>='A' && *s<='Z') ||
              (*s>='0' && *s<='9') || *s=='_' || *s=='-')) return false;
    return true;
}

static cJSON *field(cJSON *obj, const char *key) { return cJSON_GetObjectItemCaseSensitive(obj,key); }
static const char *str(cJSON *obj, const char *key) { return cJSON_GetStringValue(field(obj,key)); }
static bool number(cJSON *obj, const char *key, uint32_t *out)
{
    double x = cJSON_GetNumberValue(field(obj,key));
    if (!isfinite(x) || x<0 || x>UINT32_MAX || x!=(uint32_t)x) return false;
    *out = (uint32_t)x;
    return true;
}
static bool count(cJSON *obj, const char *key, int *out)
{
    uint32_t x;
    if (!number(obj,key,&x) || x>INT32_MAX) return false;
    *out = (int)x;
    return true;
}
static bool copy(char *dst, size_t n, const char *s)
{
    if (!s || strlen(s)>=n) return false;
    strcpy(dst,s);
    return true;
}
#define TEXT(obj, row, key) copy((row)->key, sizeof((row)->key), str(obj,#key))
#define INT(obj, row, key) count(obj,#key,&(row)->key)

static bool decode(cJSON *d, wire_view_t *v)
{
    memset(v,0,sizeof(*v));
    if (!number(d,"rev",&v->rev) || !v->rev || !cJSON_IsBool(field(d,"demo")) ||
        !cJSON_IsBool(field(d,"asleep")) || !cJSON_IsBool(field(d,"high")) ||
        !TEXT(d,v,clock) || !TEXT(d,v,zone) || !TEXT(d,v,date) ||
        !TEXT(d,v,detail) || !TEXT(d,v,selected) || !safe(v->selected,32) ||
        !INT(d,v,page) || !INT(d,v,pages) || !v->page || v->page>v->pages ||
        !INT(d,v,pending) || !INT(d,v,waiting) || !INT(d,v,review)) return false;
    v->demo = cJSON_IsTrue(field(d,"demo"));
    v->asleep = cJSON_IsTrue(field(d,"asleep"));
    v->high = cJSON_IsTrue(field(d,"high"));
    cJSON *apps=field(d,"apps"), *requests=field(d,"requests"), *opts=field(d,"options"), *o;
    if (!cJSON_IsArray(apps) || !cJSON_IsArray(requests) || !cJSON_IsArray(opts)) return false;
    unsigned mask=0;
    cJSON_ArrayForEach(o,apps) {
        if (v->app_count>=5) return false;
        wire_app_t *a=&v->apps[v->app_count++];
        if (!INT(o,a,id) || a->id>4 || (mask & (1u<<a->id)) ||
            !INT(o,a,step) || !INT(o,a,total) || !INT(o,a,done) ||
            !INT(o,a,index) || !INT(o,a,count) || a->index<1 || a->index>a->count ||
            a->step>a->total || a->done>a->total || !TEXT(o,a,status) || !TEXT(o,a,title) ||
            !TEXT(o,a,target) || !*a->target || !safe(a->target,32) ||
            !TEXT(o,a,elapsed) || !TEXT(o,a,detail) || !cJSON_IsBool(field(o,"stale"))) return false;
        // V4.6.4 and earlier send only a combined detail string.
        a->stats = field(o,"tools") != NULL;
        if (a->stats && (!TEXT(o,a,tools) || !TEXT(o,a,tokens) ||
                         !TEXT(o,a,model) || !TEXT(o,a,source))) return false;
        if (field(o,"window") && !TEXT(o,a,window)) return false;
        if (field(o,"turn") && (!TEXT(o,a,turn) || !safe(a->turn,32))) return false;
        if (field(o,"permit")) {
            if (!TEXT(o,a,permit) || !*a->permit || !safe(a->permit,32) ||
                !TEXT(o,a,wait) || !cJSON_IsBool(field(o,"danger")) ||
                !cJSON_IsBool(field(o,"can_decide"))) return false;
            a->danger = cJSON_IsTrue(field(o,"danger"));
            a->can_decide = v->demo && cJSON_IsTrue(field(o,"can_decide"));
        }
        mask |= 1u<<a->id;
        a->stale = cJSON_IsTrue(field(o,"stale"));
    }
    bool found = !v->selected[0];
    cJSON_ArrayForEach(o,requests) {
        if (v->request_count>=4) return false;
        wire_request_t *r=&v->requests[v->request_count++];
        if (!INT(o,r,app) || r->app>4 || !(mask & (1u<<r->app)) ||
            !TEXT(o,r,target) || !*r->target || !safe(r->target,32) ||
            !TEXT(o,r,kind) || !TEXT(o,r,title) || !TEXT(o,r,elapsed) ||
            !cJSON_IsBool(field(o,"stale"))) return false;
        r->stale = cJSON_IsTrue(field(o,"stale"));
        if (!r->stale && !strcmp(v->selected,r->target)) found=true;
    }
    cJSON_ArrayForEach(o,opts) {
        if (v->option_count>=4 || !copy(v->options[v->option_count],96,cJSON_GetStringValue(o))) return false;
        v->option_count++;
    }
    if (field(d,"focus_id") &&
        (!number(d,"focus_id",&v->focus_id) || !number(d,"focus_code",&v->focus_code) ||
         v->focus_code>6 || !TEXT(d,v,focus_target) || !safe(v->focus_target,32))) return false;
    v->online = true;
    v->connection = generation;
    return found;
}

static void send_frame(const char *cmd, const char *extra)
{
    char buf[448];
    int len=snprintf(buf,sizeof(buf),"{\"v\":2,\"seq\":%"PRIu32",\"cmd\":\"%s\",\"data\":{\"boot\":\"%s\",%s}}\n",
                     ++seq,cmd,boot,extra);
    if (len>0 && (size_t)len<sizeof(buf)) uart_write_bytes(PORT,buf,len);
}
static void ack(const char *cmd,uint32_t n)
{
    char body[80];
    snprintf(body,sizeof(body),"\"link\":\"%s\",\"ack\":%"PRIu32,link_id,n);
    send_frame(cmd,body);
}
static void blank(bool online)
{
    memset(&next,0,sizeof(next));
    memset(active_pin,0,sizeof(active_pin));
    next.online = next.locked = online;
    generation++;
    xQueueReset(inputs);
    xQueueOverwrite(screens,&next);
}
static bool unique(cJSON *obj)
{
    if (!cJSON_IsObject(obj)) return false;
    for (cJSON *a=obj->child; a; a=a->next)
        for (cJSON *b=a->next; b; b=b->next)
            if (!strcmp(a->string,b->string)) return false;
    return true;
}
static void receive(cJSON *msg,int64_t now)
{
    uint32_t version,n;
    cJSON *d=field(msg,"data");
    const char *cmd=str(msg,"cmd"), *b=str(d,"boot"), *id=str(d,"link");
    if (!cmd || !b || strcmp(b,boot) || !id || strlen(id)!=8 ||
        strspn(id,"0123456789abcdef")!=8 || !unique(msg) || !unique(d) ||
        !number(msg,"v",&version) || version!=2 || !number(msg,"seq",&n)) return;
    if (!strcmp(cmd,"HELLO")) {
        if (bound && strcmp(id,link_id)) return;
        if (!bound) {
            strcpy(link_id,id);
            bound=true;
            accepted=n;
            blank(true);
        }
    } else {
        if (!bound || strcmp(id,link_id)) return;
        if (!strcmp(cmd,"PING")) {
            last_rx=now;
            char stats[184];
            int used_bytes=snprintf(stats,sizeof(stats),"\"link\":\"%s\",\"ack\":%"PRIu32",\"drops\":%"PRIu32",\"reason\":%"PRIu32,
                     link_id,n,discarded,reason);
            /* Only explicit demo probes get completed animation frames.
             * Normal heartbeats and real monitoring keep their original payload. */
            if(next.demo && !next.locked && !next.asleep && cJSON_IsTrue(field(d,"lamp_probe")) &&
               used_bytes>0 && (size_t)used_bytes<sizeof(stats))
                snprintf(stats+used_bytes,sizeof(stats)-used_bytes,
                         ",\"lamp_frames\":%"PRIu32",\"ms\":%"PRIu32,
                         ui_demo_lamp_frames(),(uint32_t)now);
            send_frame("PONG",stats);
            return;
        }
        if (n!=accepted) {
            if ((uint32_t)(n-accepted)>=0x80000000u) return;
            if (!strcmp(cmd,"PC_LOCK")) blank(true);
            else if (!strcmp(cmd,"FULL_SYNC")) {
                if (!decode(d,&next)) { blank(true); return; }
                track_pins(&next);
                xQueueOverwrite(screens,&next);
            } else return;
            accepted=n;
        }
    }
    last_rx=now;
    ack("ACK",n);
}
static void parse(int64_t now)
{
    // Bound nesting before allocating a cJSON tree on a small task stack.
    int depth=0;
    bool quoted=false, escaped=false;
    for (size_t i=0; i<used; ++i) {
        char c=line[i];
        if (!c) return;
        if (escaped) { escaped=false; continue; }
        if (quoted && c=='\\') { escaped=true; continue; }
        if (c=='"') quoted=!quoted;
        if (quoted) continue;
        if ((c=='{' || c=='[') && ++depth>6) return;
        if ((c=='}' || c==']') && --depth<0) return;
    }
    if (depth || quoted) return;
    line[used]=0;
    cJSON *msg=cJSON_ParseWithLengthOpts(line,used+1,NULL,true);
    if (msg) receive(msg,now);
    cJSON_Delete(msg);
}
static void task(void *arg)
{
    uint8_t rx[512];
    char body[216];
    for (;;) {
        int len=uart_read_bytes(PORT,rx,sizeof(rx),pdMS_TO_TICKS(15));
        int64_t now=esp_timer_get_time()/1000;
        if (bound && now-last_rx>=3000) {
            bound=false;
            blank(false);
            last_ad=0;
            used=0;
            dropping=false;
        }
        if (!bound && (!last_ad || now-last_ad>=1000)) {
            snprintf(body,sizeof(body),"\"device\":\"%s\",\"model\":\"AIM-S3-43\",\"firmware\":\"%.31s\"",device,esp_app_get_description()->version);
            send_frame("DEVICE_READY",body);
            last_ad=now;
        }
        for (int i=0; i<len; i++) {
            if (rx[i]=='\n') {
                if (used && line[used-1]=='\r') used--;
                if (!dropping && used && used<=MAX_FRAME) parse(now);
                used=0;
                dropping=false;
            } else if (used<MAX_FRAME+1) line[used++]=(char)rx[i];
            else dropping=true;
        }
        intent_t intent;
        while (xQueueReceive(inputs,&intent,0)) {
            int rejected=reject_reason(&intent,esp_timer_get_time()/1000);
            if (rejected) { discarded++; reason=rejected; continue; }
            // The host independently verifies the original detail pin revision.
            if(intent.value!=2 || strcmp(intent.action,"PAGE")) intent.rev=next.rev;
            snprintf(body,sizeof(body),"\"link\":\"%s\",\"rev\":%"PRIu32",\"action\":\"%s\",\"target\":\"%s\",\"value\":%d",
                     link_id,intent.rev,intent.action,intent.target,intent.value);
            send_frame("TOUCH",body);
        }
    }
}

bool wire_receive(wire_view_t *view) { return xQueueReceive(screens,view,0)==pdTRUE; }
void wire_displayed(const wire_view_t *view)
{
    shown=view->online && !view->locked;
    shown_rev=view->rev;
    shown_generation=view->connection;
    memset(visible_pin,0,sizeof(visible_pin));
    if(shown && !view->demo && !view->asleep)
        for(int k=0; k<view->app_count; ++k) {
            const wire_app_t *a=&view->apps[k];
            if(!a->pin_epoch || !wire_pin_eligible(a)) continue;
            strcpy(visible_pin[k].target,a->target);
            visible_pin[k].epoch=a->pin_epoch;
        }
}
bool wire_touch(const char *action,const char *target,int value)
{
    if (!shown || !safe(action,19) || !safe(target,32)) return false;
    intent_t i={.value=value,.rev=shown_rev,.generation=shown_generation,.created=esp_timer_get_time()/1000};
    strcpy(i.action,action);
    strcpy(i.target,target);
    if(value==2 && !strcmp(action,"PAGE"))
        for(int k=0; k<5; ++k)
            if(visible_pin[k].epoch && !strcmp(visible_pin[k].target,target)) {
                i.pin_epoch=visible_pin[k].epoch;
                break;
            }
    return xQueueSend(inputs,&i,0)==pdTRUE;
}
void wire_start(void)
{
    uint8_t mac[6];
    ESP_ERROR_CHECK(esp_read_mac(mac,ESP_MAC_WIFI_STA));
    snprintf(boot,sizeof(boot),"%08"PRIx32,esp_random());
    snprintf(device,sizeof(device),"%02x%02x%02x%02x%02x%02x",mac[0],mac[1],mac[2],mac[3],mac[4],mac[5]);
    screens=xQueueCreate(1,sizeof(wire_view_t));
    inputs=xQueueCreate(8,sizeof(intent_t));
    ESP_ERROR_CHECK(screens && inputs ? ESP_OK : ESP_ERR_NO_MEM);
    uart_config_t cfg={.baud_rate=921600,.data_bits=UART_DATA_8_BITS,.parity=UART_PARITY_DISABLE,
        .stop_bits=UART_STOP_BITS_1,.flow_ctrl=UART_HW_FLOWCTRL_DISABLE,.source_clk=UART_SCLK_DEFAULT};
    ESP_ERROR_CHECK(uart_param_config(PORT,&cfg));
    ESP_ERROR_CHECK(uart_set_pin(PORT,43,44,UART_PIN_NO_CHANGE,UART_PIN_NO_CHANGE));
    ESP_ERROR_CHECK(uart_driver_install(PORT,16384,1024,0,NULL,0));
    ESP_ERROR_CHECK(xTaskCreatePinnedToCore(task,"aim-uart",8192,NULL,5,NULL,0)==pdPASS ? ESP_OK : ESP_ERR_NO_MEM);
}
