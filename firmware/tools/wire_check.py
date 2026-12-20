"""Replay synthetic USB v2 frames through the unmodified C firmware task."""
from pathlib import Path
import json
import shutil
import subprocess

def pack_frame(n, cmd, data):
    frame = dict(v=2, seq=n, cmd=cmd, data=data)
    encoded = json.dumps(frame, ensure_ascii=False, separators=(",", ":")).encode()
    assert len(encoded) <= 8192
    return encoded + b'\n'


def demo_views():
    apps = [dict(id=i, step=0, total=0, done=0, index=1, count=1,
                 status='执行中', title='Test', target=f'app{i}', turn=f't{i}',
                 elapsed='', detail='', stale=False) for i in range(5)]
    apps[0].update(window='窗口运行', tools='2 次', tokens='128,341,248',
                   model='gpt-6.3-astra', source='Codex · JSONL')
    apps[1].update(permit='permit1', wait='2s', detail='Test approval',
                   can_decide=True, danger=True, status='待审批')
    requests = [dict(app=i, target=target, kind=kind, title='Test', elapsed='1s', stale=False)
                for i, target, kind in [(1,'ask','approval'), (3,'choice','input')]]
    initial = dict(rev=1, demo=True, asleep=False, high=False, clock='', zone='',
                   date='', detail='', selected='', page=1, pages=1, pending=1,
                   waiting=1, review=0, apps=apps, requests=requests, options=[])
    high = dict(initial, rev=2, high=True, selected='ask')
    inputs = dict(initial, rev=3, selected='choice', options=['A','B','C'])
    asleep = dict(initial, rev=4, asleep=True, apps=[], requests=[], pending=0, waiting=0)
    return initial, high, inputs, asleep, dict(initial, rev=5)


def wire_check(tmp, run, zig, cjson):
    for name in ('driver/uart.h', 'freertos/FreeRTOS.h', 'freertos/task.h',
                 'freertos/queue.h', 'esp_mac.h', 'esp_random.h', 'esp_timer.h'):
        (tmp/name).parent.mkdir(exist_ok=True)
        (tmp/name).touch()
    shutil.copyfile(Path(__file__).with_suffix('.c'), tmp/'check.c')
    run(tmp, zig, 'cc', '-std=gnu11', '-O0', '-g0', '-I.', '-Imain', '-I'+str(cjson),
        'check.c', cjson/'cJSON.c', '-o', 'wire.exe')
    stamp = dict(boot='12345678', link='f0a090bb')

    def packet(n, cmd, data=None):
        return pack_frame(n, cmd, dict(data or {}, **stamp))

    initial, high, inputs, asleep, fresh = demo_views()
    ask, choice = (r['target'] for r in initial['requests'])
    malformed = dict(fresh, apps=fresh['apps']*2)
    frames = [
        b'boot chatter\n'+b'x'*8300+b'\n', packet(1,'HELLO'), packet(1,'HELLO'),
        packet(2,'FULL_SYNC',initial), packet(2,'FULL_SYNC',initial), b'!T0\n',
        packet(3,'FULL_SYNC',high), packet(4,'PING'), packet(5,'FULL_SYNC',inputs), b'!A2\n',
        packet(6,'FULL_SYNC',asleep), packet(7,'PC_LOCK'), packet(5,'FULL_SYNC',inputs),
        packet(8,'FULL_SYNC',fresh), packet(9,'FULL_SYNC',malformed), b'!timeout\n']
    output = run(tmp,tmp/'wire.exe',input=b''.join(frames),stdout=subprocess.PIPE,
                 timeout=10).stdout.splitlines()
    states = [tuple(map(int, row[1:].split())) for row in output if row.startswith(b'#')]
    rows = [json.loads(row) for row in output if not row.startswith(b'#')]
    assert [r['data']['ack'] for r in rows if r['cmd']=='ACK']==[1,1,2,2,3,5,6,7,8], rows
    assert [r['data']['ack'] for r in rows if r['cmd']=='PONG']==[4]
    assert rows[0]['cmd']==rows[-1]['cmd']=='DEVICE_READY'
    assert rows[0]['data']['firmware']==rows[-1]['data']['firmware']=='5.98.7'
    actions=[r['data'] for r in rows if r['cmd']=='TOUCH']
    assert actions == [dict(stamp,action='PAGE',target=ask,rev=initial['rev'],value=0),
                       dict(stamp,action='REQUEST_ACTION',target=choice,rev=inputs['rev'],value=2)]
    assert len(states)==9 and states[1][3:5]==(5,2) and states[2][-2]==1 and states[3][-1]==3, states
    assert states[4][2:5]==(1,0,0) and states[5][1:5]==(1,0,0,0)
    assert states[6][3]==5 and states[7][1:5]==(1,0,0,0) and not any(states[8]), states
    print('C UART OK:',len(states),'states,',len(rows),'frames,',len(actions),'touch events.')
    # Inject a detail tap after the old view was displayed but before
    # parsing the last byte of a newer frame. Only the pin may survive.
    def live_view(rev, **changes):
        app=dict(initial['apps'][0], status='执行中', target='current', turn='t1',
                 count=2, index=1, stale=False, tokens=str(rev))
        app.update(changes)
        return dict(initial,rev=rev,demo=False,apps=[app],requests=[],options=[],
                    pending=0,waiting=0,review=0,selected='',high=False,detail='')
    s1,s2=live_view(21),live_view(22)
    probe={'lamp_probe':True}
    probes=[packet(1,'HELLO'),packet(2,'FULL_SYNC',s1),packet(3,'PING',probe),
            packet(4,'FULL_SYNC',dict(s1,demo=True)),packet(5,'PING'),
            packet(6,'PING',probe),packet(7,'FULL_SYNC',asleep),
            packet(8,'PING',probe),packet(9,'PC_LOCK'),packet(10,'PING',probe)]
    rows=run(tmp,tmp/'wire.exe',input=b''.join(probes),stdout=subprocess.PIPE,
             timeout=10).stdout.splitlines()
    pongs=[json.loads(row)['data'] for row in rows if b'"PONG"' in row]
    assert [r['ack'] for r in pongs]==[3,5,6,8,10]
    assert pongs[2]['lamp_frames']==777 and pongs[2]['ms']==1000
    assert all('ms' not in r and 'lamp_frames' not in r for r in pongs if r['ack']!=6)
    print('Lamp counter limited to explicit awake demo probes.')
    frames=[packet(1,'HELLO'),packet(2,'FULL_SYNC',s1),
            b'!P2\n',packet(3,'FULL_SYNC',s2),
            b'!P1\n',packet(4,'FULL_SYNC',live_view(23)),
            b'!P3\n',packet(5,'FULL_SYNC',live_view(24)),
            b'!P2\n',packet(6,'FULL_SYNC',live_view(25,turn='t2')),
            b'!P2\n',packet(7,'FULL_SYNC',live_view(26,turn='t2',status='待审批')),
            packet(8,'PING')]
    output=run(tmp,tmp/'wire.exe',input=b''.join(frames),stdout=subprocess.PIPE,
               timeout=10).stdout.splitlines()
    rows=[json.loads(row) for row in output if not row.startswith(b'#')]
    touches=[r for r in rows if r['cmd']=='TOUCH']
    assert [r['data'] for r in touches]==[dict(stamp,action='PAGE',target='current',value=2,rev=21)]
    assert rows[-1]['cmd']=='PONG' and rows[-1]['data']['drops']==4
    ack={r['data']['ack']:r for r in rows if r['cmd']=='ACK'}
    assert sorted(ack)==list(range(1,8))
    print('Cross-revision detail pin OK: original revision retained, four unsafe events dropped.')
