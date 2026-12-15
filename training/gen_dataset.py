"""Generate only synthetic behaviour examples, never read a user database."""
import argparse
import datetime
import hashlib
import json
import os
from pathlib import Path
import random
import re
import subprocess
import urllib.request

ROOT = Path(__file__).resolve().parents[1]
SIZES = dict(router=6000, reader=8000, butler=3000, extractor=6000)
STEMS = ["", "please ", "could you ", "kindly ", "plese ", "would you ",
         "hey ", "can you uh ", "i need you to ", "when you can "]


def contract():
    return json.loads(subprocess.check_output([
        "cargo", "run", "--offline", "-q", "-p", "jarvis-gateway", "--bin",
        "jarvis", "--", "schema", "export"], cwd=ROOT, timeout=180))


def compact(obj):
    return json.dumps(obj, separators=(",", ":"), sort_keys=False)


def digest(path):
    with path.open("rb") as f:
        return hashlib.file_digest(f, "sha256").hexdigest()


def paraphrases():
    # No variable user inputs enter this request.
    payload = {"model": "gpt-4.1", "messages": [{"role": "user", "content":
        "Give seven different short polite English request prefixes like please or "
        "could you, including informal voice variants. One per line, letters and spaces only."}]}
    req = urllib.request.Request("https://api.openai.com/v1/chat/completions",
        data=compact(payload).encode(), headers={"Content-Type": "application/json"})
    req.add_unredirected_header("Authorization", "Bearer " + os.environ["OPENAI_API_KEY"])
    with urllib.request.urlopen(req, timeout=30) as response:
        lines = json.loads(response.read(16384))["choices"][0]["message"]["content"].splitlines()
    stems = [""] + [s.strip().lower()+" " for s in lines] + STEMS[-2:]
    if len(set(stems)) != 10 or len(stems) != 10 or not all(
            re.fullmatch("[a-z ]{2,48}", s) for s in stems[1:]):
        raise ValueError("invalid prefix set")
    return stems


def tool_ok(c, obj):
    if not isinstance(obj, dict) or set(obj) != {"tool", "args"}:
        return False
    name, args = obj["tool"], obj["args"]
    return (isinstance(name, str) and name in c["tools"] and isinstance(args, dict)
            and list(args) == c["tools"][name] and all(
                isinstance(v, str) and v.strip() and len(v) <= 512 and
                not re.search(r'["\\\x00-\x1f\x7f]', v) for v in args.values()))


def validate(c, row):
    task, data, a = row["task"], row["data"], row["answer"]
    ok = task in c["system"] and isinstance(a, str) and 0 < len(a) <= 2048
    if task == "router":
        obj = json.loads(a)
        ok &= tool_ok(c, obj)
        ok &= set(data) == {"request"} and compact(obj) == a
    elif task == "reader":
        ok &= set(data) == set(c["reader"])
        blocks = data[blocks_key(c)]
        ok &= all(type(i) is int and isinstance(s, str) for i, s in blocks)
        span, _, citation = a.rpartition(" [")
        ok &= 2 <= len(blocks) <= 6 and len({i for i, _ in blocks}) == len(blocks)
        ok &= a == "NOT_FOUND" or bool(span.strip() and any(
            span in s and citation == f"{i}]" for i, s in blocks))
    elif task == "extractor":
        ok &= set(data) == {"statement"}
        if a != "NOT_FOUND":
            obj = json.loads(a)
            ok &= set(obj) == set(c["extractor"]) and obj["subject"] == "user"
            ok &= all((ty == "String" and isinstance(obj[k], str)) or
                      (ty == "Option<i64>" and obj[k] is None)
                      for k, ty in c["extractor"].items())
            ok &= bool(obj["value"]) and obj["value"] in data["statement"]
            ok &= obj["key"] in FACT_KEYS and obj["event_time"] is None
            if obj["key"] == "birthday":
                ok &= obj["ftype"] == "date" and datetime.date.fromisoformat(obj["value"]).isoformat() == obj["value"]
            else:
                ok &= obj["ftype"] == "text"
    elif task == "butler":
        ok &= set(data) == {"request", "turns"} and 1 <= len(data["turns"]) <= 4
        ok &= all(len(pair) == 2 and all(isinstance(t, str) and t for t in pair)
                  for pair in data["turns"])
    if not ok:
        raise ValueError("invalid synthetic example")


def blocks_key(c):
    return next(k for k, v in c["reader"].items() if isinstance(v, list))


# Each position is a separate domain, including the two held-out domains.
EVENTS = {
    "work": "team meeting|client call|project review|sales demo|staff briefing|design sprint|office move|budget review|job interview|product launch",
    "home": "kitchen repair|house inspection|furniture delivery|plumbing visit|rent renewal|paint job|garden cleanup|house move|meter reading|sofa delivery",
    "travel": "train journey|hotel stay|return flight|bus trip|airport pickup|city tour|taxi booking|visa appointment|weekend trip|ferry crossing",
    "study": "math exam|biology lab|history lecture|study session|physics quiz|language class|campus visit|thesis defence|tutoring session|book club",
    "health": "dental visit|eye exam|fitness assessment|clinic appointment|yoga class|wellness check|therapy session|blood test|hospital visit|hearing test",
    "family": "birthday party|family dinner|school pickup|wedding reception|family reunion|anniversary lunch|graduation party|baby shower|engagement ceremony|family picnic",
    "finance": "tax appointment|bank visit|loan review|insurance renewal|pension meeting|mortgage review|audit meeting|savings review|payment deadline|billing cycle",
    "sports": "football match|cricket practice|tennis lesson|cycling race|swim meet|chess tournament|hockey game|running session|basketball final|badminton match",
    "arts": "gallery opening|music recital|pottery lesson|dance rehearsal|film screening|theatre show|choir practice|concert|poetry reading|painting class",
    "community": "town meeting|charity drive|park cleanup|volunteer shift|street festival|food drive|village fair|council hearing|neighbourhood walk|library fundraiser",
}
EVENTS = {domain: items.split("|") for domain, items in EVENTS.items()}
DOMAINS = list(EVENTS)
NAMES = "Rahul Meera Rohan Kavya Arjun Nisha Dev Priya Asha Ishan Neha Aman Mira Ravi Tara Varun Anika Kiran Jay Zoya".split()
SURNAMES = "Rao Patel Sharma Bose Das Kapoor Nair Joshi Sen Shah Gupta Kumar Singh Roy Desai Verma Mehta Jain Bhat Gill".split()
CITIES = "Pune Delhi Mumbai Jaipur Kochi Chennai Bengaluru Surat Nagpur Kolkata".split()
TIMES = ["in ten minutes", "at noon", "tomorrow morning", "on Friday at 5",
         "next Monday", "in 2 hours", "tonight at nine", "at 14:30",
         "the day after tomorrow", "on 12 May"]
REPEATS = ["daily", "every other day", "weekly", "each Friday at noon",
           "on weekdays", "every month", "every 3 hours", "each morning",
           "on weekends at 8", "every second Tuesday"]

# Six openings and five completions per tool. Only imperative openings take polite prefixes.
ROUTES = {
    "remember": ("remember this:|note this down:|save this:|keep a note:|rember this:|write this down:",
                 "{note}|I just learned {note}|it turns out {note}|I confirmed {note}|I found out {note}"),
    "recall": ("recall|pull up|read back|retrieve|bring back|recall for me",
               "my note on {item}|what I told you about {item}|the saved details for {item}|my {item} notes|what you remember about {item}"),
    "search": ("search|scan|look through|check|serch|go through",
               "my files for {item}|the archive for {item}|my notes for {item}|messages mentioning {item}|documents about {item}"),
    "remind": ("remind me|ping me|nudge me|send me a reminder|remnd me|give me a heads-up",
               "{when} to {job}|to {job} {when}|{when} so I remember to {job}|{when} about this: {job}|{when} and tell me to {job}"),
    "schedule": ("schedule|set up|create|add|schedul|start",
                 "a recurring reminder to {job} {when}|an alert {when} to {job}|a repeating task: {job} {when}|a routine to {job} {when}|a reminder {when}: {job}"),
    "vault_get": ("show me|get|look up|retrieve|ask the cloud for|check online for",
                  "my {label} password|the PIN for {label}|my saved {label} passcode|the access code for {label}|my {label} pasword"),
    "vault_put": ("store|save|keep|record|save securely|put away",
                  "{secret} as my {label} PIN|my {label} password {secret}|the code {secret} for {label}|this vault entry: {label} = {secret}|my new {label} passcode: {secret}"),
    "device": ("check|show me|report|look up|check on|display",
               "phone status {context}|battery level {context}|device health {context}|remaining charge {context}|my phone's status {context}"),
    "cloud": ("turn|switch|set|go ahead and turn|quickly switch|manually set",
              "cloud {mode} {context}|cloud mode {mode} {context}|cloud access {mode} {context}|the cloud option {mode} {context}|cloud processing {mode} {context}"),
    "chat": ("tell me|give me|make up|write|compose|invent",
             "a joke about {item}|a rhyme about {item}|a pun about {item}|a short story about {item}|a limerick about {item}"),
    "abstain": ("try to|find a way to|use your powers to|figure out how to|somehow|do whatever it takes to",
                "predict exactly how {item} will go|stop time during {item}|teleport me to {item}|read minds at {item}|change the past before {item}"),
    "clarify": ("change|move|adjust|update|fix|switch",
                "that thing for {item}|the other one for {item}|it for {item}|that part about {item}|the usual thing for {item}"),
}

# Standalone questions and fragments need their own syntax.
FRAGMENTS = {
    "remember": "note to self: {note}", "recall": "did I mention {item}?",
    "search": "files mentioning {item}?", "remind": "reminder {when}: {job}",
    "schedule": "repeat {when}: {job}", "vault_get": "my {label} PIN?",
    "vault_put": "vault: {label} PIN {secret}", "device": "battery {context}?",
    "cloud": "cloud {mode} {context}", "chat": "a pun about {item}?",
    "abstain": "can you teleport me to {item}?", "clarify": "that one for {item}?",
}


def router(group, i, stems):
    j, tool_index = divmod(i, len(ROUTES))
    tool = list(ROUTES)[tool_index]
    domain = DOMAINS[group]
    slot = (j + group + tool_index + 3 * (j // 10)) % 10
    item = EVENTS[domain][slot]
    context = f"before my {item}"
    note = f"the {item} is in {CITIES[(slot+j//10)%10]}"
    job = ["prepare for", "confirm", "check the time of", "review plans for", "follow up on"][j//10] + " the " + item
    when = (REPEATS if tool == "schedule" else TIMES)[(slot + j//10) % 10]
    label = item + " portal"
    secret = f"TEST-{group}{j:02}"
    mode = "on" if (slot + j//10) % 2 else "off"
    args = {
        "remember": dict(text=note), "recall": dict(query=item), "search": dict(query=item),
        "remind": dict(when=when, text=job), "schedule": dict(when=when, text=job),
        "vault_get": dict(label=label), "vault_put": dict(label=label, value=secret),
        "device": dict(action="status"), "cloud": dict(mode=mode),
    }
    if j >= 45:
        pattern = FRAGMENTS[tool]
    else:
        starts, ends = ROUTES[tool]
        opening, ending = divmod(j % 30, 5)
        prefix = stems[1 + (j + group) % 7] if j >= 30 else ""
        pattern = prefix + starts.split("|")[opening] + " " + ends.split("|")[ending]
    request = pattern.format(**locals())
    return {"request": request}, compact(dict(tool=tool, args=args.get(tool, {})))


def person(i):
    return NAMES[i % 20] + " " + SURNAMES[i // 20 % 20]


def date(i):
    return str(datetime.date(1987, 1, 1) + datetime.timedelta(days=i))


READERS = {
    "wifi password": lambda i: f"DemoNet-{i:04}",
    "birthday": date,
    "appointment time": lambda i: f"{8+i%12}:{i//12%60:02}",
    "ticket price": lambda i: f"Rs {75+i}",
    "address": lambda i: f"{i+1} Example Lane",
    "phone number": lambda i: f"+1 202 555 01{i%100:02}",
    "door code": lambda i: f"{8400+i}",
    "brother's name": person,
    "wedding date": date,
    "order quantity": lambda i: f"{i+2} boxes",
    "locker number": lambda i: f"L-{i+1}",
    "platform": lambda i: str(1+i%12),
    "flight number": lambda i: f"XX {201+i}",
    "manager's name": person,
    "meeting city": lambda i: CITIES[i%10],
    "shirt size": lambda i: f"{36+i%10} cm",
    "library due date": date,
    "desk number": lambda i: f"D{i+1}",
    "delivery weight": lambda i: f"{1+i} kg",
    "race duration": lambda i: f"{25+i} minutes",
}


def reader(c, family, i, stem, rng, missing):
    value = READERS[family]
    name = person(i)
    offset = rng.randrange(400)
    size = rng.randint(2, 6)
    # Similar names, same field. Include unrelated fields on both hits and misses.
    others = rng.sample(range(1, 20), size)
    # Shuffle nearby values independently of the target name and block order.
    values = [value(offset+k) for k in range(size)]
    rng.shuffle(values)
    texts = [f"{person(i+j*20)} • {family}: {v}" for j, v in zip(others, values)]
    hit = f"{name} • {family}: {values[0]}"
    if not missing:
        texts[0] = hit
    if size > 2 or (missing and rng.choice([True, False])):
        texts[-1] = f"{name} • record updated {date(i+9000)}"
    rng.shuffle(texts)
    answer = f"{values[0]} [{texts.index(hit)+1}]" if hit in texts else "NOT_FOUND"
    question = stem + ["find", "give me", "look up", "check"][i%4] + f" {name}'s {family}"
    return {k: list(enumerate(texts, 1)) if isinstance(v, list) else question
            for k, v in c["reader"].items()}, answer


BUTLER = {
    "welcome": ("Welcome them", "Welcome, {name}!"),
    "thanks": ("Thank them", "Thank you, {name}!"),
    "birthday wish": ("Wish them a happy birthday", "Happy birthday, {name}!"),
    "farewell": ("Say goodbye", "Goodbye, {name}!"),
    "apology": ("Apologize for being late", "Sorry I'm late, {name}."),
    "unknown age": ("Guess my age", "I don't know your age."),
    "congratulations": ("Congratulate them", "Congratulations, {name}!"),
    "morning": ("Send a morning greeting in words", "Good morning, {name}!"),
    "encouragement": ("Cheer them on", "You've got this, {name}!"),
    "invite": ("Invite them to tea", "Tea with me, {name}?"),
    "uppercase": ("Name in capitals", "{upper}"),
    "initials": ("Just their initials", "{initials}"),
    "signature": ("Sign off with their name", "Regards, {name}"),
    "recovery": ("Wish them a speedy recovery", "Get well soon, {name}!"),
    "good night": ("Say good night", "Good night, {name}."),
    "first name": ("First name only", "{first}"),
    "last name": ("Surname only", "{last}"),
    "unknown home": ("Guess where I live", "I don't know where you live."),
    "toast": ("Make a toast", "To {name}!"),
    "luck": ("Wish them luck", "Good luck, {name}!"),
    "lowercase": ("Lowercase the name", "{lower}"),
    "salutation": ("Start a letter", "Dear {name},"),
    "check in": ("Ask how they are", "How are you, {name}?"),
    "reunion": ("Greet them after a long time", "Long time no see, {name}!"),
    "unknown job": ("Guess my profession", "I don't know your profession."),
    "reverse": ("Surname first, with a comma", "{last}, {first}"),
    "holiday": ("Wish them happy holidays", "Happy holidays, {name}!"),
    "safe trip": ("Wish them safe travels", "Safe travels, {name}!"),
    "unknown birthday": ("Guess my birthday", "I don't know your birthday."),
    "praise": ("Praise their work", "Great work, {name}!"),
}


def butler(family, i, stem):
    name = person(i)
    first, last = name.split()
    turns = [[f"Let's draft a message for {name}.", "What should it say?"],
             ["Keep it short.", "Sure."], ["No emojis.", "Of course."],
             ["One line only.", "Understood."]]
    request, answer = BUTLER[family]
    return {"request": stem + request, "turns": turns[:1+i%4]}, answer.format(
        name=name, upper=name.upper(), lower=name.lower(), first=first, last=last,
        initials=first[0]+last[0])


# Semantic categories describe the scenarios. Candidate.ftype is date or text.
FACTS = {
    "attribute/city": "I live in @",
    "attribute/name": "my name is @",
    "attribute/birthday": "my birthday is @",
    "negative/question": "do I live in @?",
    "relationship/brother_city": "my brother Rahul lives in @",
    "relationship/sister": "my sister is @",
    "relationship/mentor": "my mentor is @",
    "preference/holiday_city": "my favourite holiday city is @",
    "decision/move": "I decided to move to @",
    "directive/contact": "always check with @",
    "event/graduation": "I graduated in @",
    "negative/hypothetical": "what if I moved to @?",
    "attribute/hometown": "my hometown is @",
    "preference/artist": "my favourite artist is @",
    "decision/venue": "I chose @ for the wedding",
    "event/birthplace": "I was born in @",
    "directive/approver": "ask @ before booking anything",
    "relationship/roommate": "my roommate is @",
    "attribute/work_city": "I work in @",
    "negative/uncertain": "maybe my next stop will be @",
    "preference/author": "I like reading @ best",
    "decision/designer": "I picked @ as the designer",
    "event/visit": "I visited @ last summer",
    "directive/exclude_city": "never suggest flights via @",
    "relationship/coach": "my coach is @",
    "decision/campus": "I settled on the campus in @",
    "event/conference": "I attended a conference in @",
    "negative/command": "write a poem about @",
    "preference/airport_city": "I prefer flying out of @",
    "directive/driver": "always request @ as my driver",
    "attribute/office": "my office is in @",
    "relationship/cousin": "my cousin is @",
    "decision/supplier": "I selected @ as our supplier",
    "correction/birthday": "my birthday was recorded incorrectly, it is @",
    "negative/rumour": "could @ be my destination?",
    "directive/translator": "use @ as my translator",
    "relationship/neighbour": "my neighbour is @",
    "preference/chef": "my favourite chef is @",
    "negative/fiction": "imagine a world where I live in @",
    "document/birthday": "my birth certificate lists my date of birth as @",
}
FACT_KEYS = {f.split("/")[1] for f in FACTS if not f.startswith("negative/")}
PEOPLE = set("name sister mentor contact artist approver roommate author designer coach driver cousin supplier translator neighbour chef".split())
INTROS = ["", "Actually, ", "Well, ", "By the way, ", "Hey, ", "Um, ", "Oh, ",
          "Just thinking, ", "So, ", "One more thing, ", "Listen, ", "Sorry, ",
          "Wait, ", "Also, ", "Before I forget, "]


def extractor(family, i):
    category, key = family.split("/")
    if key == "birthday":
        value = date(i + {"attribute": 0, "correction": 365, "document": 730}[category])
    else:
        value = person(i) if key in PEOPLE else CITIES[i%10]
    pattern = FACTS[family]
    if key == "city" and i // 10 % 2:
        pattern = "I moved to @"
    statement = INTROS[i//10] + pattern.replace("@", value)
    answer = "NOT_FOUND" if category == "negative" else compact(dict(
        subject="user", key=key, value=value, ftype="date" if key == "birthday" else "text",
        event_time=None))
    return {"statement": statement}, answer


def generate(c, tiny=False, stems=STEMS):
    splits = {"train": [], "dev": [], "test": []}
    seen = set()
    rng = random.Random(14)
    families = dict(router=DOMAINS, reader=list(READERS), butler=list(BUTLER), extractor=list(FACTS))
    for task, total in SIZES.items():
        width = len(families[task]) // 10
        for group, stem in enumerate(stems):
            split = "train" if group < 8 else ("dev" if group == 8 else "test")
            count = (10 if task == "reader" else 12) if tiny else total // 10
            missing = set()
            if task == "reader":
                per_family = count if tiny else count // width
                for start in range(0, count, per_family):
                    missing.update(rng.sample(range(start, start + per_family), per_family * 3 // 10))
            for index in range(count):
                slot, i = divmod(index, count // width)
                family = families[task][group * width + slot]
                if task == "router":
                    data, answer = router(group, index + (group * 12 if tiny else 0), stems)
                elif task == "reader":
                    data, answer = reader(c, family, i, stem, rng, index in missing)
                elif task == "butler":
                    data, answer = butler(family, i, stem)
                else:
                    data, answer = extractor(family, i)
                row = dict(task=task, template=f"{task}:{family}", data=data, answer=answer)
                validate(c, row)
                key = (task, compact(data))
                if key in seen:
                    raise ValueError("duplicate input")
                seen.add(key)
                splits[split].append(row)
    for rows in splits.values():
        rng.shuffle(rows)
    return splits


def report(splits):
    from collections import Counter, defaultdict
    tasks, tools = Counter(), Counter()
    families = defaultdict(list)
    for split, rows in splits.items():
        for row in rows:
            tasks[row["task"]] += 1
            if row["task"] == "router":
                tools[json.loads(row["answer"])["tool"]] += 1
            families[split, row["template"]].append(row)
    print("Tasks", dict(tasks))
    print("Tools", dict(tools))
    for (split, family), rows in sorted(families.items()):
        print(split, family, len(rows))
        for row in random.sample(rows, min(3, len(rows))):
            print(compact(row))


if __name__ == "__main__":
    p = argparse.ArgumentParser()
    p.add_argument("out", type=Path)
    p.add_argument("--tiny", action="store_true")
    p.add_argument("--api", action="store_true")
    p.add_argument("--report", action="store_true")
    args = p.parse_args()
    c = contract()
    splits = generate(c, args.tiny, paraphrases() if args.api else STEMS)
    if args.report:
        report(splits)
    args.out.mkdir(parents=True, exist_ok=True)
    (args.out/"schema.json").write_text(compact(c))
    for name, rows in splits.items():
        (args.out/(name+".jsonl")).write_text("".join(compact(r)+"\n" for r in rows))
