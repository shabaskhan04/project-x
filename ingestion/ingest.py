"""Laptop only. Embedded by the storage CLI."""
import argparse
from collections import defaultdict
from datetime import datetime, timedelta, timezone
from email import policy
from email.parser import BytesParser
from email.utils import parsedate_to_datetime
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import resource
import sqlite3
import subprocess
import sys
import tempfile
import xml.etree.ElementTree as ET
import zipfile

LIMIT = 64 << 20
UTC = timezone.utc
SECRET = re.compile(r"""(?ix)
    \b(?:pass(?:word|code|phrase|wd)?|pwd|pin|otp|secret|code|token|bearer|
    (?:api|access|private|recovery|ssh)[ _-]?key|key|credential|verification[ _-]?number)\b
    |\b(?:sk-|ghp_|AKIA|eyJ)[\w.-]{10,}|-----BEGIN .*PRIVATE KEY
    |(?<![\w-])\d{4,8}(?![\w-])|\b(?=\w*\d)(?=\w*[a-zA-Z])\w{20,}
""")
FACT = re.compile(r'(?i)\bmy (city|name|birthday|employer) is ([^.!?\n]{1,100})')
SPACE = re.compile(r'\s+')


class Secret:
    def __init__(self, value):
        self.value = value

    def __repr__(self):
        return '***'


def digest(data):
    return sha256(data).hexdigest()


def date(value):
    if value is None:
        return None
    if str(value).isdigit() and len(str(value)) in (10, 13):
        return datetime.fromtimestamp(int(value) / (1000 if len(str(value)) == 13 else 1), UTC)
    dt = datetime.fromisoformat(str(value))
    return dt if dt.tzinfo else dt.replace(tzinfo=UTC)


def resolve(text, dt):
    if not dt:
        return text
    days = 'monday tuesday wednesday thursday friday saturday sunday'.split()
    def replace(m):
        word = m[0].lower()
        delta = -1 if word == 'yesterday' else (days.index(word[5:]) - dt.weekday()) % 7 or 7
        return (dt.date() + timedelta(days=delta)).isoformat()
    return re.sub(r'(?i)\b(?:yesterday|next (?:' + '|'.join(days) + r'))\b', replace, text)


def convert(raw, *cmd):
    with tempfile.TemporaryFile() as output:
        subprocess.run(cmd, input=raw, stdout=output, stderr=subprocess.DEVNULL,
                       timeout=60, check=True)
        if output.tell() > LIMIT:
            raise ValueError
        output.seek(0)
        return output.read().decode()


def documents(ext, raw):
    if ext == '.pdf':
        text = convert(raw, 'pdftotext', '-', '-')
    elif ext in ('.png', '.jpeg', '.jpg', '.tiff'):
        text = convert(raw, 'tesseract', 'stdin', 'stdout')
    elif ext == '.docx':
        import io
        with zipfile.ZipFile(io.BytesIO(raw)) as z:
            if z.getinfo('word/document.xml').file_size > LIMIT:
                raise ValueError
            xml = ET.fromstring(z.read('word/document.xml'))
            text = '\n'.join(''.join(p.itertext()) for p in xml.iter()
                             if p.tag.split('}')[-1] == 'p')
    elif ext in ('.md', '.txt', '.markdown'):
        text = raw.decode('utf-8-sig')
    else:
        raise ValueError
    for section in re.split(r'(?m)(?=^#{1,6} )|\n\s*\n', text):
        yield None, None, '', section


def chats(raw):
    data = json.loads(raw)
    for m in data if isinstance(data, list) else data['messages']:
        body = m.get('text', m.get('body', m.get('message', '')))
        if isinstance(body, list):
            body = ''.join(x if isinstance(x, str) else x['text'] for x in body)
        yield (str(m.get('chat_id', m.get('thread_id', 'chat'))),
               date(m.get('timestamp', m.get('date', m.get('date_unixtime')))),
               m.get('from') or m.get('sender') or m.get('author') or '', body)


def mailbox(raw):
    for part in re.split(br'(?m)^From [^\n]*\n', raw):
        if not part.strip():
            continue
        msg = BytesParser(policy=policy.default).parsebytes(part)
        body = msg.get_body(('plain',))
        if body:
            subject = re.sub('(?i)^(re: *)+', '', str(msg.get('Subject', '')))
            dt = parsedate_to_datetime(msg['Date']) if msg['Date'] else None
            yield subject or None, date(dt), str(msg.get('From','')), subject+' '+body.get_content()


def calendar(raw):
    from zoneinfo import ZoneInfo
    event = {}
    for line in re.sub(r'\r?\n[ \t]', '', raw.decode('utf-8-sig')).splitlines():
        key, _, value = line.partition(':')
        name = key.split(';')[0]
        if line == 'BEGIN:VEVENT':
            event = {}
        elif line == 'END:VEVENT':
            yield None, event.get('DTSTART'), '', ' '.join(event.get(k,'') for k in ('SUMMARY','DESCRIPTION','LOCATION'))
        elif name == 'DTSTART':
            dt = date(value)
            if ';TZID=' in key:
                dt = dt.replace(tzinfo=ZoneInfo(key.split('TZID=')[1].split(';')[0]))
            event[name] = dt
        else:
            event[name] = value


ADAPTERS = {'.json': chats, '.mbox': mailbox, '.ics': calendar}


def windows(text):
    words = []
    size = 0
    for word in text.split():
        if size + len(word) > 1200 or (size > 850 and words[-1].endswith(('.', '?', '!'))):
            if words:
                yield ' '.join(words)
            words = words[-16:] if size < 2000 else []
            size = sum(len(x)+1 for x in words)
        words.append(word)
        size += len(word)+1
    if words:
        yield ' '.join(words)


def chunks(records):
    threads = defaultdict(list)
    for thread, dt, speaker, body in records:
        body = resolve(body, dt)
        if thread is None:
            for piece in windows(body):
                yield piece, dt, dt, set()
        else:
            threads[thread].append((dt, speaker, body))
    for turns in threads.values():
        lines, names = [], set()
        start = last = None
        for dt, speaker, body in turns:
            if lines and (len(lines)>=8 or not dt or not last or
                          not 0 <= (dt-last).total_seconds() <= 1800 or
                          sum(map(len, lines))+len(body)>2400):
                yield ' '.join(lines), start, last, names
                lines, names = [], set()
            if not lines:
                start = dt
            last = dt
            if speaker:
                names.add(speaker.lower())
            lines.append(f'{speaker}: {body}' if speaker else body)
        if lines:
            yield ' '.join(lines), start, last, names


def entities(text, names, extractor=None):
    names.update(x.lower() for x in re.findall(r'\b(?:with|met) ([A-Z][a-z]+)', text))
    places = {x.lower() for x in re.findall(r'\b(?:in|at|to) ([A-Z][a-z]+)', text)}
    if extractor:
        for kind, span in extractor(text):
            if span in text and kind in ('person','place'):
                (names if kind=='person' else places).add(span.lower())
    return ' '.join(sorted(names)), ' '.join(sorted(places))


class Deduper:
    def __init__(self):
        self.exact = set()
        self.samples = {}

    def duplicate(self, text):
        key = digest(text.encode())
        if key in self.exact:
            return True
        if len(self.exact) >= 1_000_000:
            raise ValueError
        self.exact.add(key)
        words = text.casefold().split()
        if len(words) < 30:
            return False
        shingles = {digest(' '.join(words[i:i+5]).encode())[:16] for i in range(len(words)-4)}
        sample = sorted(shingles)[:8]
        for token in sample:
            other = self.samples.get(token)
            if other and len(shingles & other) >= .9 * len(shingles | other):
                return True
        for token in sample:
            self.samples[token] = shingles
        return False


def review(db, args):
    if args.accept or args.reject:
        with db:
            if not db.execute('update candidates set state=? where id=?',
                              ('approved' if args.accept else 'rejected',args.accept or args.reject)).rowcount:
                raise ValueError
    for row in db.execute('select id,kind,source,position,state from candidates order by id'):
        print(*row, '***')


def pipeline(a, db, out):
    seen = Deduper()
    stats = dict(chunks=0, secrets=0, facts=0, duplicates=0, skipped=0)
    total = sha256(a.model.encode())
    batch = []

    def flush():
        missing = {}
        for payload, key, text in batch:
            if not db.execute('select 1 from vectors where k=?',(key,)).fetchone():
                missing[key] = text
        if missing:
            result = subprocess.run([a.jarvis,'bundle-embed',a.model,str(a.port)],
                                    input=json.dumps(list(missing.values())).encode(),
                                    capture_output=True, timeout=720, check=True)
            with db:
                for key, line in zip(missing,result.stdout.splitlines(),strict=True):
                    db.execute('insert into vectors values(?,?)',(key,bytes(json.loads(line))))
        for payload, key, _ in batch:
            emb, = db.execute('select emb from vectors where k=?',(key,)).fetchone()
            checksum = digest(payload.encode()+emb)
            out.execute('insert into items values(?,?,?)',(payload,emb,checksum))
            total.update(checksum.encode())
        print('Embedded', stats['chunks'], flush=True)
        batch.clear()

    def candidate(kind, value):
        stats['secrets' if kind=='secret' else 'facts'] += 1
        if db:
            db.execute('insert or ignore into candidates(kind,source,position,value) values(?,?,?,?)',
                       (kind,source,pos,value.value))

    for path in a.sources:
        if path.resolve() in a.skip:
            stats['skipped'] += 1
            continue
        if not path.is_file() or path.stat().st_size > LIMIT:
            raise ValueError
        raw = path.read_bytes()
        source = digest(raw)
        ext = path.suffix.lower()
        records = ADAPTERS[ext](raw) if ext in ADAPTERS else documents(ext,raw)
        clean = []
        for pos,(thread,dt,speaker,body) in enumerate(records,1):
            private = Secret(body)
            if SECRET.search(speaker+' '+body):
                candidate('secret',private)
                continue
            body = SPACE.sub(' ',body).strip()
            if not body:
                continue
            for m in FACT.finditer(body):
                candidate(m[1].lower(), Secret(m[2]))
            clean.append((thread,dt,SPACE.sub(' ',speaker).strip(),body))
        for text,start,end,names in chunks(clean):
            if len(text.encode())>65536 or '\0' in text:
                raise ValueError
            if seen.duplicate(text):
                stats['duplicates'] += 1
                continue
            people, place = entities(text,names)
            if max(len(people.encode()),len(place.encode()))>1024:
                raise ValueError
            stats['chunks'] += 1
            if out:
                payload = json.dumps(dict(source=source,text=text,people=people,place=place,
                                          ts=start and int(start.timestamp()),end=end and int(end.timestamp())),
                                     ensure_ascii=False)
                batch.append((payload,digest((a.model+'\0'+text).encode()),text))
                if len(batch)==128:
                    flush()
    if out:
        if batch:
            flush()
        db.commit()
        out.execute('insert into manifest values(1,?,?,?,1)',(a.model,stats['chunks'],total.hexdigest()))
        out.commit()
    print(json.dumps(stats))


def main():
    os.umask(0o077)
    resource.setrlimit(resource.RLIMIT_AS,(1536<<20,1536<<20))
    resource.setrlimit(resource.RLIMIT_FSIZE,(2<<30,2<<30))
    p = argparse.ArgumentParser(exit_on_error=False)
    p.add_argument('jarvis')
    p.add_argument('bundle',type=Path)
    p.add_argument('sources',nargs='*',type=Path)
    p.add_argument('--skip',action='append',type=Path,default=[])
    p.add_argument('--dry-run',action='store_true')
    p.add_argument('--review',action='store_true')
    choice = p.add_mutually_exclusive_group()
    choice.add_argument('--accept',type=int)
    choice.add_argument('--reject',type=int)
    p.add_argument('--fake',action='store_const',dest='model',const='fake384-v1')
    p.add_argument('--model')
    p.add_argument('--port',type=int,default=8081)
    a, unknown = p.parse_known_intermixed_args()
    if unknown or a.bundle.suffix!='.jbundle':
        raise ValueError
    a.skip = {path.resolve() for path in a.skip}
    if a.dry_run:
        a.model = ''
        return pipeline(a,None,None)
    side = Path(str(a.bundle)+'.private')
    if side.is_symlink() or (side.exists() and side.stat().st_mode & 0o077):
        raise ValueError
    db = sqlite3.connect(side)
    db.executescript("""
        pragma trusted_schema=off;
        create table if not exists candidates(id integer primary key,kind text,source text,
            position integer,value text,state text default 'pending',unique(kind,source,position,value));
        create view if not exists vault_import as select * from candidates where kind='secret' and state='approved';
        create table if not exists vectors(k text primary key,emb blob);
    """)
    if a.review:
        return review(db,a)
    if not a.sources or not a.model or len(a.model.encode())>256 or a.accept or a.reject:
        raise ValueError
    db.execute('create table if not exists published(name text primary key)')
    if a.bundle.is_symlink():
        raise ValueError
    if a.bundle.exists() and not db.execute('select 1 from published where name=?',(str(a.bundle.resolve()),)).fetchone():
        raise ValueError
    with tempfile.TemporaryDirectory(dir=a.bundle.parent) as tmp:
        target = Path(tmp)/'bundle'
        out = sqlite3.connect(target)
        out.executescript("""
            create table manifest(version integer,model text,n integer,digest text,complete integer);
            create table items(payload text,emb blob,checksum text);
        """)
        pipeline(a,db,out)
        out.close()
        db.execute('insert or ignore into published values(?)',(str(a.bundle.resolve()),))
        db.commit()
        target.replace(a.bundle)


if __name__ == '__main__':
    try:
        main()
    except Exception:
        sys.exit('Ingestion failed')
