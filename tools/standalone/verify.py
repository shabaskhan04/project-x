"""Check self-extracting payloads without executing binaries."""
import base64
import hashlib
import io
from pathlib import Path
import sys
import tarfile

for osname,targets in [('android',{'arm64-v8a':183,'armeabi-v7a':40}),('linux',{'x86_64':62})]:
    script=Path(sys.argv[1])/f'setup-{osname}.sh'
    header,body=script.read_bytes().split(b'\n__PROJECT_X_ARCHIVE__\n')
    payload=base64.b64decode(body)
    assert b'digest='+hashlib.sha256(payload).hexdigest().encode() in header
    with tarfile.open(fileobj=io.BytesIO(payload)) as tar:
        for file in tar:
            assert file.isfile() and '..' not in file.name and not file.name.startswith('/')
            assert '.env' not in file.name and not file.name.endswith(('.gguf','.db','.key'))
        for arch,machine in targets.items():
            for program in ('jarvis','llama-server'):
                info=tar.getmember(f'{arch}/{program}')
                elf=tar.extractfile(info).read(20)
                assert info.mode & 0o100 and elf[:4]==b'\x7fELF' and int.from_bytes(elf[18:20],'little')==machine
        print(osname, 'verified',list(targets))
