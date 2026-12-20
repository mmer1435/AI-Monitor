"""Verify the exact four binary sections before exporting a single-flash image."""
from hashlib import sha256
import json
import os
from pathlib import Path
import sys
from zipfile import ZipFile, ZIP_DEFLATED

FW = Path(__file__).resolve().parents[1]
SDK = Path(os.getenv('AIM_SDK', Path.home()/'aim-esp'))
IDF = Path(os.getenv('IDF_PATH', SDK/'framework/esp-idf-v5.5.2'))
STAGE = Path(os.getenv('AIM_STAGE', SDK/'ai-monitor-public')).resolve()
BIN = STAGE/'build'
NAME = 'AI Monitor ESP32-S3 V5.1.10'
IMAGE = 'aim-5.1.10-full.bin'


def require(condition, reason):
    if not condition:
        raise RuntimeError(reason)


def verify():
    for rel in ['CMakeLists.txt', 'sdkconfig.defaults', 'partitions.csv', 'dependencies.lock',
                *(f.relative_to(FW) for f in (FW/'main').rglob('*') if f.is_file())]:
        require((FW/rel).read_bytes()==(STAGE/rel).read_bytes(), str(rel))
    data = json.loads((BIN/'flasher_args.json').read_bytes())
    require(data['extra_esptool_args']['chip']=='esp32s3' and
            data['flash_settings']['flash_size']=='16MB', 'hardware')
    require(data['flash_files']=={'0x0':'bootloader/bootloader.bin', '0x8000':'partition_table/partition-table.bin',
                                  '0x19000':'ota_data_initial.bin', '0x20000':'ai_monitor.bin'}, 'partitions')
    image = (BIN/IMAGE).read_bytes()
    parts = {}
    cursor = 0
    for addr, filename in sorted(data['flash_files'].items(),key=lambda x:int(x[0],16)):
        raw = (BIN/filename).read_bytes()
        pos = int(addr,16)
        require(pos>=cursor and image[cursor:pos]==b'\xff'*(pos-cursor), 'padding')
        cursor = pos+len(raw)
        require(raw and image[pos:cursor]==raw, filename)
        if filename in ('ai_monitor.bin','bootloader/bootloader.bin'):
            require(raw[0]==0xe9 and int.from_bytes(raw[12:14],'little')==9, 'chip id')
            require(raw[23]==1 and raw[-32:]==sha256(raw[:-32]).digest(), 'appended digest')
        parts[addr] = dict(file=filename,bytes=len(raw),sha256=sha256(raw).hexdigest())
    require(len(image)==cursor and cursor<=0x7d0000, 'size')
    require((BIN/'ai_monitor.bin').read_bytes()[48:80].rstrip(b'\0')==b'5.1.10', 'version')
    return dict(board='Waveshare ESP32-S3-Touch-LCD-4.3 SKU 25948', target='esp32s3',
                firmware='5.1.10', esp_idf='5.5.2', lvgl='9.2.2', physical_tested=False,
                file=IMAGE, offset='0x0', bytes=len(image), sha256=sha256(image).hexdigest(), sections=parts)


def export(report):
    files = {
        IMAGE: BIN/IMAGE, 'aim-5.1.10-app.bin': BIN/'ai_monitor.bin', '使用说明.md': FW/'FLASH.md', 'BOARD.md': FW/'BOARD.md',
        'licenses/Noto-Sans-SC-OFL.txt': FW/'main/assets/OFL.txt',
        'licenses/LVGL.txt': STAGE/'managed_components/lvgl__lvgl/LICENCE.txt',
        'licenses/ESP-IDF.txt': IDF/'LICENSE',
        'licenses/FreeRTOS.txt': IDF/'components/freertos/FreeRTOS-Kernel/LICENSE.md',
        'licenses/cJSON.txt': IDF/'components/json/cJSON/LICENSE',
    }
    for name in ('LICENSE', 'COPYRIGHT.md', 'THIRD_PARTY_NOTICES.md', 'DISCLAIMER.md', 'AI_DISCLOSURE.md', 'PRIVACY.md'):
        files[name] = FW.parent / name
    blobs = {name:path.read_bytes() for name,path in files.items()}
    blobs['manifest.json'] = json.dumps(report,indent=2).encode('utf8')+b'\n'
    folder = Path(os.getenv('AIM_OUTPUT', FW.parent/'release'))/NAME
    archive = folder.with_name(NAME+'.zip')
    require(not folder.exists() and not archive.exists(), 'preserve existing release')
    folder.mkdir(parents=True)
    with ZipFile(archive,'x',compression=ZIP_DEFLATED) as z:
        for name,raw in blobs.items():
            out = folder/name
            out.parent.mkdir(exist_ok=True)
            with out.open('xb') as file:
                file.write(raw)
            z.write(out,NAME+'/'+name)
    with ZipFile(archive) as z:
        require(z.testzip() is None and len(z.namelist())==len(blobs), 'archive')
        for name,raw in blobs.items():
            require(z.read(NAME+'/'+name)==raw==(folder/name).read_bytes(), name)
    print('ZIP SHA256',sha256(archive.read_bytes()).hexdigest())


if __name__ == '__main__':
    result = verify()
    print(json.dumps(result,indent=2))
    if sys.argv[1:]==['--release']:
        export(result)
