"""Run LVGL and the production C frame decoder offline with Zig on Windows."""
from pathlib import Path
import os
import shutil
import subprocess
import sys
from tempfile import TemporaryDirectory

HERE = Path(__file__).resolve().parent
SDK = Path(os.getenv('AIM_SDK', Path.home()/'aim-esp'))
ZIG = Path(os.getenv('ZIG', shutil.which('zig') or SDK/'host/ziglang/zig.exe'))
LV = Path(os.getenv('AIM_LVGL', Path(os.getenv('AIM_STAGE', SDK/'ai-monitor-public'))/'managed_components/lvgl__lvgl'))
JSON_DIR = Path(os.getenv('IDF_PATH', SDK/'framework/esp-idf-v5.5.2'))/'components/json/cJSON'
FLAGS = subprocess.CREATE_NO_WINDOW | subprocess.IDLE_PRIORITY_CLASS


def run(tmp, *args, **kwargs):
    env = dict(os.environ, ZIG_GLOBAL_CACHE_DIR=str(tmp/'zig-global'),
               ZIG_LOCAL_CACHE_DIR=str(tmp/'zig-local'), TMP=str(tmp), TEMP=str(tmp))
    return subprocess.run(args, cwd=tmp, creationflags=FLAGS, env=env, check=True, **kwargs)


def ui_check(tmp):
    # MinGW COFF .incbin uses the same flash symbol as the ESP-IDF embed step.
    (tmp/'assets.S').write_text('.section .rdata\n.balign 8\n.globl _binary_monitor_bin_start\n'
                               '_binary_monitor_bin_start:\n.incbin "main/assets/monitor.bin"\n',
                               encoding='ascii')
    shutil.copyfile(HERE/'ui_check.c', tmp/'ui_check.c')
    sources = [str(f.relative_to(LV)).replace('\\','/') for f in (LV/'src').rglob('*.c')]
    (tmp/'sources.rsp').write_text('\n'.join(f'"{LV.as_posix()}/{s}"' for s in sources), encoding='utf8')
    run(tmp, ZIG, 'cc', '-std=gnu11', '-O0', '-g0', '-DLV_CONF_SKIP', '-DLV_COLOR_DEPTH=16',
        '-DLV_USE_STDLIB_MALLOC=LV_STDLIB_CLIB', '-I'+str(LV), '-Imain',
        'ui_check.c', 'assets.S', '@sources.rsp', '-o', 'ui.exe')
    result = run(tmp, tmp/'ui.exe', stdout=subprocess.PIPE)
    print(result.stdout.decode('utf-8',errors='replace'), flush=True)
    if '--preview' in sys.argv:
        from PIL import Image
        dest = Path(os.getenv('AIM_PREVIEW_DIR', HERE.parents[1]/'docs/firmware-preview'))
        dest.mkdir(parents=True, exist_ok=True)
        for path in sorted(tmp.glob('*.rgb565')):
            if '--466' in sys.argv and not path.stem.endswith('466'):
                continue
            rgb = Image.frombytes('RGB', (800,480), path.read_bytes(), 'raw', 'BGR;16')
            out = dest/(path.stem+'.png')
            if out.exists():
                assert Image.open(out).tobytes() == rgb.tobytes(), 'existing preview differs'
            else:
                rgb.save(out)
            print(out.name, out.stat().st_size)


def main():
    with TemporaryDirectory(prefix='aim-host-check-') as folder:
        tmp = Path(folder)
        shutil.copytree(HERE.parent/'main', tmp/'main')
        # Use a distinct test descriptor so hard-coded release strings fail both checks.
        (tmp/'main/esp_app_desc.h').write_text(
            '#pragma once\ntypedef struct { char version[32]; } esp_app_desc_t;\n'
            'static inline const esp_app_desc_t *esp_app_get_description(void) {\n'
            '    static const esp_app_desc_t app = {"5.98.7"}; return &app;\n}\n',encoding='ascii')
        if '--wire' not in sys.argv:
            ui_check(tmp)
        if '--ui' not in sys.argv:
            from wire_check import wire_check
            wire_check(tmp, run, ZIG, JSON_DIR)
    assert not tmp.exists()


if __name__ == '__main__':
    main()
