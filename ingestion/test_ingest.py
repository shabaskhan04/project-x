import json
import os
from pathlib import Path
import sqlite3
import subprocess
import tempfile
import unittest
import zipfile
from PIL import Image, ImageDraw, ImageFont

jarvis = Path(os.environ.get("JARVIS", "target/release/jarvis")).resolve()


class Pipeline(unittest.TestCase):
    def test_roundtrip(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            def run(*args, ok=True):
                p = subprocess.run([jarvis, *args], cwd=root, capture_output=True, timeout=60)
                self.assertEqual(p.returncode == 0, ok)
                return p.stdout

            (root/'a.txt').write_text('My city is Pune')
            (root/'a.md').write_text('# Notes\nGarden plans\n# Private\npassword: syntheticword')
            (root/'skip.txt').write_text('Excluded')
            (root/'a.json').write_text(json.dumps({"messages":[
                {"from":"Ana","date":"2024-03-01T01:00:00+05:30","text":"yesterday in Delhi"},
                {"sender":"Bo","timestamp":1709251200,"body":"next Friday"},
                {"sender":"Bo","timestamp":1709251201,"body":"PIN 123456"}]}))
            (root/'a.mbox').write_text('From a@example.org Thu Jan  1 00:00:00 1970\nSubject: Mail\n\nMailbox lunch\n')
            (root/'a.ics').write_text('BEGIN:VCALENDAR\nBEGIN:VEVENT\nDTSTART:20240101T120000Z\nSUMMARY:Concert yesterday\nEND:VEVENT\nEND:VCALENDAR')
            with zipfile.ZipFile(root/'a.docx','w') as z:
                z.writestr('word/document.xml','<p><t>Document</t></p>')
            im = Image.new('RGB',(700,150),'white')
            ImageDraw.Draw(im).text((20,20),'Sunshine',font=ImageFont.load_default(size=64),fill='black')
            im.save(root/'a.png')
            # Small text PDF with a standard font
            stream = 'BT /F1 24 Tf 30 100 Td (Mountain) Tj ET'
            pdf = '%PDF-1.4\n'
            offsets = []
            for body in ['/Type /Catalog /Pages 2 0 R','/Type /Pages /Kids [3 0 R] /Count 1',
                         '/Type /Page /Parent 2 0 R /MediaBox [0 0 300 200] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R',
                         '/Type /Font /Subtype /Type1 /BaseFont /Helvetica',f'/Length {len(stream)} >>\nstream\n{stream}\nendstream']:
                offsets.append(len(pdf))
                pdf += f'{len(offsets)} 0 obj\n<< {body}' + (' >>' if len(offsets)<5 else '') + '\nendobj\n'
            xref = len(pdf)
            pdf += 'xref\n0 6\n0000000000 65535 f \n'+''.join(f'{i:010} 00000 n \n' for i in offsets)
            (root/'a.pdf').write_text(pdf+f'trailer << /Root 1 0 R /Size 6 >>\nstartxref\n{xref}\n%%EOF')
            bundle = 'test.jbundle'
            args = ['ingest',bundle,'--fake','--skip','skip.txt',*sorted(p.name for p in root.iterdir())]
            run(*args,'--dry-run')
            self.assertFalse((root/bundle).exists())
            run(*args)
            run(*args)
            review = run('ingest',bundle,'--review')
            self.assertFalse(b'syntheticword' in review or b'123456' in review)
            with sqlite3.connect(root/(bundle+'.private')) as private:
                self.assertEqual(private.execute("select count(*) from candidates where kind='secret'").fetchone()[0],2)
                candidate = private.execute("select id from candidates where kind='secret'").fetchone()[0]
                self.assertEqual(private.execute("select count(*) from candidates where kind='city'").fetchone()[0],1)
                run('ingest',bundle,'--review','--accept',str(candidate))
                self.assertEqual(private.execute('select count(*) from vault_import').fetchone()[0],1)
            run('import',bundle)
            db = sqlite3.connect(root/'jarvis.db')
            def count():
                return db.execute('select count(*) from oplog').fetchone()[0]
            before = count()
            self.assertGreater(before,7)
            run('import',bundle)
            self.assertEqual(before,count())
            corpus = ' '.join(x[0] for x in db.execute('select text from chunks'))
            for word in 'Garden Pune Sunshine Mountain Document Mailbox 2024-02-29 2024-03-08 2023-12-31'.split():
                self.assertTrue(word in corpus, word)
            self.assertFalse(any(w in corpus for w in ['syntheticword','123456','Excluded']))
            self.assertTrue(db.execute('select min(length(emb))=384 from chunks').fetchone()[0])
            with sqlite3.connect(root/bundle) as b:
                b.execute("update items set payload='{}' where rowid=1")
            b.close()
            private.close()
            run('import',bundle,ok=False)
            self.assertEqual(before,count())
            db.close()

    def test_rules(self):
        from ingestion.ingest import chunks, date, resolve, windows, Deduper, entities
        dt = date('2024-03-01T00:01:00+05:30')
        self.assertEqual(resolve('next Friday',dt),'2024-03-08')
        self.assertEqual(resolve('yesterday',None),'yesterday')
        turns = list(chunks([('a',dt,'Ana','Hello'),('a',dt,'Bo','Hello'),
                             ('a',date('2024-03-01T02:00:00+05:30'),'Bo','Later')]))
        self.assertEqual(len(turns),2)
        self.assertEqual(turns[0][-1],{'ana','bo'})
        self.assertEqual(entities('in Pune',set(),lambda _: [('person','invented')]),('', 'pune'))
        token = 'ab-' * 80
        self.assertTrue(any(token in s for s in windows('word '*220+token)))
        seen = Deduper()
        paragraph = ' '.join(f'word{i}' for i in range(80))
        self.assertFalse(seen.duplicate(paragraph))
        self.assertTrue(seen.duplicate(paragraph+' extra'))
