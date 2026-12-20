/* Portable test double for the ESP-IDF HAL. The UART loop, parser and
 * acknowledgement and touch encoders come directly from main/wire.c. */
#include <stdint.h>
#include <stdlib.h>
#include <stdio.h>
#include <string.h>
#include <fcntl.h>
#include <io.h>
#include "wire.h"
typedef struct { size_t size; int full; unsigned char data[sizeof(wire_view_t)]; } queue_t;
typedef queue_t *QueueHandle_t;
static queue_t slots[2];
static int allocated;
static int64_t host_time=1000000;
uint32_t ui_demo_lamp_frames(void) { return 777; }
static wire_view_t frame;
static queue_t *xQueueCreate(int length, size_t size) {
    if(size>sizeof(frame) || allocated==2) abort();
    queue_t *q = &slots[allocated++];
    q->size=size;
    return q;
}
static int xQueueSend(queue_t *q, void *src, int timeout) {
    memcpy(q->data,src,q->size);
    return q->full=1;
}
static int xQueueReceive(queue_t *q, void *dst, int timeout) {
    if(!q->full) return 0;
    q->full=0;
    memcpy(dst,q->data,q->size);
    return 1;
}
#define xQueueOverwrite(q,v) xQueueSend(q,v,0)
#define xQueueReset(q) ((q)->full=0)
#define pdTRUE 1
#define pdPASS 1
#define pdMS_TO_TICKS(ms) (ms)
#define ESP_OK 0
#define ESP_ERR_NO_MEM 1
#define ESP_ERROR_CHECK(err) do { if((err)!=0) abort(); } while(0)
#define UART_NUM_0 0
#define UART_DATA_8_BITS 8
#define UART_PARITY_DISABLE 0
#define UART_STOP_BITS_1 1
#define UART_HW_FLOWCTRL_DISABLE 0
#define UART_SCLK_DEFAULT 0
#define uart_param_config(...) 0
#define uart_set_pin(...) 0
#define uart_driver_install(...) 0
#define xTaskCreatePinnedToCore(...) 1
#define esp_read_mac(mac, type) (memset(mac,0x55,6),0)
#define esp_random() 0x12345678u
#define esp_timer_get_time() host_time
typedef struct { int baud_rate, data_bits, parity, stop_bits, flow_ctrl, source_clk; } uart_config_t;
static int uart_write_bytes(int port, const char *text, int len) {
    return fwrite(text,1,len,stdout);
}
static int uart_read_bytes(int port, uint8_t *dst, size_t n, int timeout);
#include "wire.c"
static int uart_read_bytes(int port, uint8_t *dst, size_t n, int timeout) {
    static int first=1, overlap=0;
    if(first) { first=0; return 0; }
    if(wire_receive(&frame)) {
        wire_displayed(&frame);
        if(frame.app_count==5 && (!frame.apps[1].permit[0] || !frame.apps[1].can_decide ||
           !frame.apps[1].danger || !frame.apps[1].wait[0] || !frame.apps[1].detail[0] ||
           !frame.apps[0].stats ||
           !frame.apps[0].turn[0] || strcmp(frame.apps[0].window,"窗口运行") ||
           strcmp(frame.apps[0].tools,"2 次") || strcmp(frame.apps[0].tokens,"128,341,248") ||
           strcmp(frame.apps[0].model,"gpt-6.3-astra") || strcmp(frame.apps[0].source,"Codex · JSONL"))) abort();
        printf("#%d %d %d %d %d %lu %d %d\n",frame.online,frame.locked,frame.asleep,frame.app_count,
               frame.request_count,(unsigned long)frame.rev,frame.high,frame.option_count);
    }
    char buf[64];
    if(!fgets(buf,sizeof(buf),stdin)) exit(0);
    if(buf[0]=='!' && !used && !dropping) {
        if(buf[1]=='T') {
            int i=buf[2]-'0';
            if(!wire_touch("PAGE",frame.requests[i].target,0)) abort();
        } else if(buf[1]=='A') {
            if(!wire_touch("REQUEST_ACTION",frame.selected,buf[2]-'0')) abort();
        } else if(buf[1]=='P') {
            overlap=buf[2]-'0';
        } else host_time+=3100000;
        return 0;
    }
    size_t len=strlen(buf);
    if(len>n) abort();
    // Generate a tap on the old screen just as the next FULL_SYNC finishes.
    if(overlap && buf[len-1]=='\n') {
        if(!wire_touch("PAGE",frame.apps[0].target,overlap)) abort();
        overlap=0;
    }
    memcpy(dst,buf,len);
    return len;
}

static void pin_cases(void) {
    const wire_app_t normal={.id=0,.target="current",.turn="original",.index=1,.count=2,.status="执行中"};
    for(int k=0;k<18;k++) {
        next=(wire_view_t){.online=true,.rev=10,.app_count=1};
        next.apps[0]=normal;
        track_pins(&next);
        wire_displayed(&next);
        intent_t event;
        if(!wire_touch("PAGE","current",2) || !xQueueReceive(inputs,&event,0) ||
           !event.pin_epoch || event.rev!=10) abort();
        next.rev++;
        switch(k) {
        case 0: strcpy(next.apps[0].tokens,"777"); break;
        case 1: strcpy(next.apps[0].turn,"other"); break;
        case 2: strcpy(next.apps[0].target,"another"); break;
        case 3: next.apps[0].stale=true; break;
        case 4: strcpy(next.apps[0].status,"待审批"); break;
        case 5: strcpy(next.apps[0].permit,"permit"); break;
        case 6: next.apps[0].danger=true; break;
        case 7: next.apps[0].can_decide=true; break;
        case 8: next.apps[0].turn[0]=0; break;
        case 9: next.apps[0].index=2; break;
        case 10: next.apps[0].count=3; break;
        case 11: next.app_count=0; break;
        case 12: next.demo=true; break;
        case 13: next.asleep=true; break;
        case 14: next.app_count=2; next.apps[1]=normal; next.apps[1].id=1; break;
        case 15: next.app_count=2; next.apps[1].id=1; strcpy(next.apps[1].target,"other"); break;
        case 16: next.apps[0].id=2; break;
        case 17: strcpy(next.apps[0].status,"等待输入"); break;
        }
        track_pins(&next);
        if(!k) {
            if(reject_reason(&event,event.created+2000) || reject_reason(&event,event.created+2001)!=2) abort();
            event.value=1;
            if(!reject_reason(&event,1000)) abort();
            event.value=3;
            if(!reject_reason(&event,1000)) abort();
            event.value=2;
            next.locked=true;
            if(!reject_reason(&event,1000)) abort();
            next.locked=false;
            bound=false;
            if(!reject_reason(&event,1000)) abort();
            bound=true;
            event.generation++;
            if(!reject_reason(&event,1000)) abort();
            continue;
        }
        if(!reject_reason(&event,1000)) abort();
        // Re-appearance must not revive a stale pin after an intermediate frame.
        next=(wire_view_t){.online=true,.rev=12,.app_count=1};
        next.apps[0]=normal;
        track_pins(&next);
        if(!reject_reason(&event,1000)) abort();
    }
}

int main(void) {
    _setmode(_fileno(stdin),_O_BINARY);
    _setmode(_fileno(stdout),_O_BINARY);
    wire_start();
    bound=true;
    pin_cases();
    memset(&next,0,sizeof(next));
    next.rev=2;
    next.app_count=1;
    strcpy(next.apps[0].target,"current");
    intent_t trial={.rev=1,.target="current",.action="FOCUS_SESSION"};
    if(reject_reason(&trial,1000)!=0 || reject_reason(&trial,2001)!=2) abort();
    next.apps[0].stale=true;
    if(reject_reason(&trial,1000)!=4) abort();
    strcpy(trial.action,"REQUEST_ACTION");
    if(reject_reason(&trial,1000)!=3) abort();
    trial.generation++;
    if(reject_reason(&trial,1000)!=1) abort();
    bound=false;
    memset(&next,0,sizeof(next));
    task(NULL);
    return 1;
}
