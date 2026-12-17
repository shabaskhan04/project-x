"""Build two self-extracting bash installers from release binaries."""
import base64
import hashlib
from pathlib import Path
import subprocess
import sys
import tarfile
import tempfile

root = Path(__file__).resolve().parents[2]
src = Path(__file__).resolve().parent
build, linux, native, output = map(Path, sys.argv[1:])
output.mkdir(exist_ok=True, parents=True)
for platform, targets in {
    'linux': {'x86_64': ''},
    'android': {'arm64-v8a': 'aarch64-linux-android', 'armeabi-v7a': 'armv7-linux-androideabi'}
}.items():
    if not all((build/triple/'release/jarvis').exists() for triple in targets.values()):
        print('Waiting for', platform)
        continue
    with tempfile.TemporaryDirectory() as work:
        path = Path(work)/'archive.tgz'
        with tarfile.open(path,'w:gz',compresslevel=5) as archive:
            for file in [root/'xcore.sh', src/'r1.bash', root/'docs/VERCEL_DASHBOARD.md',
                         root/'tools/worker/worker.py', *root.glob('supabase/migrations/*.sql'),
                         *root.glob('dashboard/app/**/*.ts*'), *root.glob('dashboard/components/**/*.tsx'), *root.glob('dashboard/lib/**/*.ts'), *root.glob('dashboard/app/**/*.css'),
                         *root.glob('dashboard/*.json'), *root.glob('dashboard/*.ts'), *root.glob('dashboard/*.mjs')]:
                assert not file.is_symlink()
                archive.add(file, 'common/'+('r1.bash' if file.parent==src else str(file.relative_to(root))))
            archive.add(native.parent/'j16/llama.cpp/LICENSE','common/llama-LICENSE')
            for arch,triple in targets.items():
                for file in [build/triple/'release/jarvis', (native/arch/'llama.cpp' if triple else linux)/'bin/llama-server']:
                    dest=Path(work)/file.name
                    subprocess.run(['llvm-strip','-o',dest,file],check=True)
                    archive.add(dest,arch+'/'+file.name)
        blob=path.read_bytes()
        script=(src/'setup.in').read_text().replace('@PLATFORM@',platform).replace('@DIGEST@',hashlib.sha256(blob).hexdigest())
        target=output/f'setup-{platform}.sh'
        target.write_bytes(script.encode()+base64.encodebytes(blob))
        target.chmod(0o755)
        print(target,target.stat().st_size)
