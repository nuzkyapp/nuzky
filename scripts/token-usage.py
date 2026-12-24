#!/usr/bin/env python3
"""Measures what one message to an AI agent costs in tokens, and whether the video it makes is as good.

    scripts/token-usage.py run --agent claude-panel --scenario short-cut --runs 3
    scripts/token-usage.py run --agent all --scenario all --runs 3
    scripts/token-usage.py run --agent chatgpt --scenario reel --runs 3 --checkout before=../main --checkout after=.
    scripts/token-usage.py run <the same as before> --resume <measurement.json>    the runs a stopped measurement lacks
    scripts/token-usage.py table <measurement.json>...     the numbers as Markdown, before beside after
    scripts/token-usage.py blind <measurement.json>...     the finished videos and answers under numbers, key apart
    scripts/token-usage.py first-request                   how much every agent sends before it has done anything

Scenarios, their messages and what the result has to be are in scripts/token-usage/scenarios.json. A run is one message
on a project of its own, sent by the code the app sends it with: chatgpt is the AI panel's own ChatGPT turn,
claude-panel, codex and opencode are Claude Code, Codex and OpenCode as the panel starts them and claude-terminal is Claude Code in a terminal with Nuzky's MCP
server as Connect sets it up, with no other settings of the user's. Between the agent and its provider stands a proxy on
this computer that passes everything on unchanged and reads what the provider reports, so every agent is counted the
same way. What a provider does not report is null here and "not measured" in the table; nothing is estimated. What the
input is made of (input_by_part) is counted apart afterwards, by the provider too, and is not part of the numbers.

Input tokens always include cached ones: OpenAI counts them in input_tokens, Anthropic beside it, so for Claude the three
numbers are added up. With several checkouts the runs alternate, so both see the same hour and the same load; an even
number of runs lets each go first as often, which matters for what is read from cache. A run the provider refused for a
limit is tried again within ten minutes, however long the provider asks to wait; a run that did not finish for another
reason stays out of the averages and counts as not passed.

Each measurement gets a folder of its own in tmp-test/token-usage with measurement.json and, per run, the project, the
export, the answer and every request without its pictures. Several can go on at once, on one computer or more.

The provider comes from the environment, never from the command line:
    NUZKY_TOKENS_CHATGPT_API, NUZKY_TOKENS_CHATGPT_KEY    a Responses API, such as https://api.openai.com/v1
    NUZKY_TOKENS_CLAUDE_API, NUZKY_TOKENS_CLAUDE_KEY      a Messages API without /v1, such as https://api.anthropic.com

Needs Claude Code for the Claude agents, FFmpeg and what scripts/fixtures.sh puts in tmp-test; the first run downloads
144 MB of a public-domain NASA interview.
"""
import argparse, collections, concurrent.futures, datetime, gzip, hashlib, http.client, http.server, json, math, os
import platform, random, re, secrets, shutil, signal, statistics, struct, subprocess, sys, threading, time, urllib.parse, urllib.request
import uuid, zlib
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
HERE = ROOT / 'scripts' / 'token-usage'
PLAN = json.loads((HERE / 'scenarios.json').read_text())
OUT = ROOT / 'tmp-test' / 'token-usage'
CACHE = Path(os.environ.get('NUZKY_DEPS') or Path.home() / '.cache' / 'nuzky' / 'deps') / 'token-usage'
AGENTS = ('chatgpt', 'claude-panel', 'claude-terminal')
# Measured when named: what the panel starts besides Claude Code, OpenCode on Claude.
ALSO = ('codex', 'opencode')
MODELS = PLAN['models'] | {'codex': PLAN['models']['chatgpt'],
                           'opencode': {**PLAN['models']['claude-panel'], 'model': f"anthropic/{PLAN['models']['claude-panel']['model']}"}}
LIMIT_STATUS = (429, 503, 529)
WAIT_FOR_LIMIT_S = 600
PRINT = threading.Lock()


def say(*words):
    with PRINT:
        print(time.strftime('%H:%M:%S'), *words, flush=True)


# --- Media ------------------------------------------------------------------------------------------------

def sha256(path):
    digest = hashlib.sha256()
    with open(path, 'rb') as file:
        while chunk := file.read(1 << 20):
            digest.update(chunk)
    return digest.hexdigest()


def ffmpeg(*args):
    subprocess.run(['ffmpeg', '-v', 'error', '-y', *map(str, args)], check=True)


def png(path, pixel, size=800):
    rows = b''.join(b'\0' + b''.join(bytes(pixel(x, y)) for x in range(size)) for y in range(size))
    chunk = lambda kind, data: struct.pack('>I', len(data)) + kind + data + struct.pack('>I', zlib.crc32(kind + data))
    path.write_bytes(b'\x89PNG\r\n\x1a\n' + chunk(b'IHDR', struct.pack('>IIBBBBB', size, size, 8, 2, 0, 0, 0))
                     + chunk(b'IDAT', zlib.compress(rows, 9)) + chunk(b'IEND', b''))


def spotlight(x, y):
    if y > 640 and ((x - 400) / 300) ** 2 + ((y - 690) / 60) ** 2 < 1:
        return 255, 236, 150
    lit = 90 < y <= 690 and abs(x - 400) < 40 + (y - 90) * 0.42
    return (214, 178, 70) if lit else (90, 90, 100) if abs(x - 400) < 60 and 40 < y <= 90 else (24, 24, 34)


def people(x, y):
    for middle, colour in ((190, (226, 98, 78)), (400, (70, 150, 210)), (610, (96, 176, 110))):
        if (x - middle) ** 2 + (y - 290) ** 2 < 70 ** 2 or (((x - middle) / 95) ** 2 + ((y - 560) / 180) ** 2 < 1 and y < 620):
            return colour
    return 244, 240, 232


def interview(out):
    media = PLAN['media']['interview.mp4']
    source = CACHE / f"{media['sha256']}.mp4"
    if not (source.is_file() and sha256(source) == media['sha256']):
        say('downloading the interview')
        part = source.with_suffix(f'.{os.getpid()}.part')
        request = urllib.request.Request(media['url'], headers={'Range': f"bytes=0-{media['bytes'] - 1}"})
        with urllib.request.urlopen(request, timeout=60) as answer, open(part, 'wb') as file:
            left = media['bytes']
            while left and (chunk := answer.read(min(1 << 20, left))):
                file.write(chunk)
                left -= len(chunk)
        if sha256(part) != media['sha256']:
            part.unlink()
            sys.exit('token-usage: the interview does not match its SHA-256')
        part.replace(source)
    say('making the interview with its restarted sentences')
    cuts = ''.join(f'[0:v]trim={a}:{b},setpts=PTS-STARTPTS[v{i}];[0:a]atrim={a}:{b},asetpts=PTS-STARTPTS[a{i}];'
                   for i, (a, b) in enumerate(media['keep_s']))
    joined = ''.join(f'[v{i}][a{i}]' for i in range(len(media['keep_s'])))
    ffmpeg('-i', source, '-filter_complex', f"{cuts}{joined}concat=n={len(media['keep_s'])}:v=1:a=1[v][a]", '-map', '[v]',
           '-map', '[a]', '-r', 30, '-c:v', 'libx264', '-preset', 'veryfast', '-crf', 24, '-pix_fmt', 'yuv420p',
           '-c:a', 'aac', '-b:a', '128k', '-movflags', '+faststart', out)


MAKE = {
    'interview.mp4': interview,
    'black.mp4': lambda out: ffmpeg('-f', 'lavfi', '-i', 'color=black:s=1280x720:r=30:d=12', '-f', 'lavfi', '-i',
                                    'anullsrc=r=48000:cl=mono:d=12', '-c:v', 'libx264', '-pix_fmt', 'yuv420p', '-c:a', 'aac', out),
    'spotlight.png': lambda out: png(out, spotlight),
    'people.png': lambda out: png(out, people),
}


def media_file(name):
    if name == 'sample':
        return ROOT / 'assets' / 'sample' / 'spotlight-effect.mp4'
    made = CACHE / hashlib.sha256((Path(__file__).read_text().split('# --- Media')[1].split('# --- ')[0]
                                   + json.dumps(PLAN['media'])).encode()).hexdigest()[:16]
    file = made / name
    if not file.is_file():
        made.mkdir(parents=True, exist_ok=True)
        part = made / f'.{os.getpid()}-{threading.get_ident()}-{name}'
        MAKE[name](part)
        part.replace(file)
    return file


def record(words, segments, said):
    return {'version': 3, 'fingerprint': '', 'duration_us': 0, 'model': said['model'], 'language': said['language'],
            'words': words, 'segments': segments, 'alignment': said['alignment']}


def transcript(name):
    """The words in a file: the sample's own record, or the interview's words where its splices put them."""
    if name == 'sample':
        return json.loads((ROOT / 'assets' / 'sample' / 'transcript.json').read_text())
    if name != 'interview.mp4':
        return None
    said, words, segments, at = json.loads((HERE / 'interview.json').read_text()), [], [], 0
    for start, end in PLAN['media'][name]['keep_s']:
        start, end = round(start * 1000), round(end * 1000)
        moved = lambda t: (min(max(t, start), end) - start + at) * 1000
        kept = [w for w in said['words'] if start <= w[0] and w[1] <= end]
        words += [{'start_us': moved(a), 'end_us': moved(b), 'text': text, 'probability': sure} for a, b, text, sure in kept]
        for a, b, text in said['segments']:
            if b > start and a < end:
                inside = ' '.join(w[2] for w in kept if a <= (w[0] + w[1]) / 2 < b)
                if inside:
                    segments.append({'start_us': moved(a), 'end_us': moved(b), 'text': text if a >= start and b <= end else inside})
        at += end - start
    return record(words, segments, said)


# --- Proxy ------------------------------------------------------------------------------------------------

def provider(name):
    api, key = (os.environ.get(f'NUZKY_TOKENS_{name.upper()}_{what}') for what in ('API', 'KEY'))
    if not api or not key:
        sys.exit(f'token-usage: set NUZKY_TOKENS_{name.upper()}_API and NUZKY_TOKENS_{name.upper()}_KEY')
    return api.rstrip('/'), key


def signed(name, key):
    return {'x-api-key': key} if name == 'claude' and key.startswith('sk-ant-api') else {'Authorization': f'Bearer {key}'}


def usage_of(text):
    """The usage in an answer, in this script's terms, from its server-sent events or its JSON; None when the answer broke
    off, as its numbers are then not the final ones. Also whether it says a limit was reached."""
    events = [line[5:].strip() for line in text.splitlines() if line.startswith('data:')] or [text]
    merged, model, stop, whole, limited = None, None, None, events == [text], False
    for event in events:
        try:
            event = json.loads(event)
        except ValueError:
            continue
        kind, answer = event.get('type'), event.get('response') or event.get('message') or event
        answer = answer if isinstance(answer, dict) else event
        whole = whole or kind in ('response.completed', 'response.incomplete', 'message_stop')
        if kind in ('error', 'response.failed'):
            limited = limited or bool(re.search(r'rate_limit|usage_limit|insufficient_quota|overloaded', json.dumps(answer.get('error') or event)))
        if kind in ('response.completed', 'response.incomplete', 'message_start', 'message', 'message_delta') or 'usage' in event:
            model = answer.get('model') or model
            stop = (event.get('delta') or {}).get('stop_reason') or answer.get('status') or stop
            found = event.get('usage') or answer.get('usage')
            if found:
                merged = {**(merged or {}), **{k: v for k, v in found.items() if v is not None}}
    if merged is None or not whole:
        return None, model, stop, limited
    if 'input_tokens_details' in merged or 'cache_read_input_tokens' not in merged:
        inside, out = merged.get('input_tokens_details') or {}, merged.get('output_tokens_details') or {}
        usage = {'input_tokens': merged.get('input_tokens'), 'cache_read_tokens': inside.get('cached_tokens'),
                 'cache_write_tokens': inside.get('cache_write_tokens'), 'output_tokens': merged.get('output_tokens'),
                 'reasoning_tokens': out.get('reasoning_tokens')}
    else:
        read, write = merged.get('cache_read_input_tokens') or 0, merged.get('cache_creation_input_tokens') or 0
        usage = {'input_tokens': merged['input_tokens'] + read + write, 'cache_read_tokens': read,
                 'cache_write_tokens': write, 'output_tokens': merged.get('output_tokens'),
                 'reasoning_tokens': (merged.get('output_tokens_details') or {}).get('thinking_tokens')}
    return usage, model, stop, limited


def offered_tools(body):
    """The tools a request carries; Codex puts them into its input."""
    items = body.get('input') if isinstance(body.get('input'), list) else []
    return (body.get('tools') or []) + [tool for item in items if item.get('type') == 'additional_tools' for tool in item['tools']]


class Proxy(http.server.ThreadingHTTPServer):
    """Passes one run's requests on to the provider as they came, with the key, and keeps what the provider reports."""
    daemon_threads = False

    def __init__(self, name, folder):
        super().__init__(('127.0.0.1', 0), Handler)
        self.name, (self.api, self.key), self.folder = name, provider(name), folder
        self.requests, self.lock, self.secret = [], threading.Lock(), secrets.token_hex(16)
        folder.mkdir(parents=True, exist_ok=True)
        threading.Thread(target=self.serve_forever, daemon=True).start()

    @property
    def address(self):
        return f'http://127.0.0.1:{self.server_port}'

    def handle_error(self, request, client_address):
        """An agent that hangs up, as after Stop, is no error of the proxy's."""

    def keep(self, number, body, entry):
        def light(value):
            if isinstance(value, dict):
                data = value.get('data') if value.get('type') == 'base64' else value.get('image_url')
                if isinstance(data, str) and len(data) > 1000:
                    name = hashlib.sha256(data.encode()).hexdigest()[:16]
                    (self.folder / name).write_text(data)
                    return {**value, ('data' if value.get('type') == 'base64' else 'image_url'): f'file:{name}'}
                return {key: light(inner) for key, inner in value.items()}
            return [light(inner) for inner in value] if isinstance(value, list) else value
        for private in ('metadata', 'client_metadata', 'safety_identifier'):
            body.pop(private, None)
        with gzip.open(self.folder / f'{number:03}.json.gz', 'wt') as file:
            json.dump(light(body), file)
        with self.lock:
            self.requests.append(entry)


class Handler(http.server.BaseHTTPRequestHandler):
    protocol_version = 'HTTP/1.0'

    def log_message(self, *args):
        pass

    def do_GET(self):
        self.forward(None)

    def do_POST(self):
        length = self.headers.get('Content-Length')
        if length is not None:
            return self.forward(self.rfile.read(int(length)))
        body = b''
        while size := int(self.rfile.readline().split(b';')[0] or b'0', 16):
            body += self.rfile.read(size)
            self.rfile.readline()
        self.forward(body)

    def forward(self, body):
        proxy, started = self.server, time.time()
        given = self.headers.get('x-api-key') or (self.headers.get('Authorization') or '').removeprefix('Bearer ')
        if not secrets.compare_digest(given, proxy.secret):
            return self.send_error(401, 'not this run')
        to = urllib.parse.urlsplit(proxy.api)
        connection = (http.client.HTTPSConnection if to.scheme == 'https' else http.client.HTTPConnection)(to.netloc, timeout=900)
        dropped = ('host', 'authorization', 'x-api-key', 'accept-encoding', 'content-length', 'transfer-encoding', 'connection')
        headers = {k: v for k, v in self.headers.items() if k.lower() not in dropped} | signed(proxy.name, proxy.key)
        try:
            connection.request(self.command, to.path + self.path, body, headers)
            answer = connection.getresponse()
        except OSError as error:
            return self.send_error(502, type(error).__name__)
        self.send_response(answer.status)
        for name, value in answer.getheaders():
            if name.lower() not in ('content-length', 'transfer-encoding', 'connection', 'set-cookie', 'date', 'server'):
                self.send_header(name, value)
        self.end_headers()
        text, first = b'', None
        try:
            while chunk := answer.read1(65536):
                first = first or time.time()
                text += chunk
                self.wfile.write(chunk)
                self.wfile.flush()
        finally:
            connection.close()
            if body and urllib.parse.urlsplit(self.path).path.endswith(('/responses', '/messages')):
                self.note(body, answer, text.decode(errors='replace'), started, first)

    def note(self, body, answer, text, started, first):
        body = json.loads(body)
        usage, model, stop, limited = usage_of(text)
        with self.server.lock:
            self.server.count = number = getattr(self.server, 'count', 0) + 1
        self.server.keep(number, body, {
            'number': number, 'status': answer.status, 'model': model or body.get('model'), 'stop': stop,
            'refused': answer.status in LIMIT_STATUS or limited,
            'effort': (body.get('reasoning') or body.get('output_config') or {}).get('effort'),
            'side': not offered_tools(body), 'started': started, 'seconds': round(time.time() - started, 2),
            'first_byte_s': first and round(first - started, 2), 'retry_after': answer.getheader('retry-after'),
            **(usage or dict.fromkeys(('input_tokens', 'cache_read_tokens', 'cache_write_tokens', 'output_tokens', 'reasoning_tokens'))),
            'beta': self.headers.get('anthropic-beta'),
        })


# --- What a request is made of ------------------------------------------------------------------------------

def bodies(folder):
    return {int(file.name[:3]): json.loads(gzip.open(file, 'rt').read()) for file in sorted(folder.glob('*.json.gz'))}


def short(name):
    return re.sub(r'^mcp__nuzky__', '', name or '')


def exchanges(folder):
    """Every tool call of a run with its answer, in order, read from the requests that carried them."""
    calls = collections.OrderedDict()
    for number, body in bodies(folder).items():
        for item in body.get('input') or [] if isinstance(body.get('input'), list) else []:
            if item.get('type') in ('function_call', 'custom_tool_call'):
                calls.setdefault(item['call_id'], {'tool': item['name'], 'arguments': item.get('arguments') or item.get('input') or ''})
            elif item.get('type') in ('function_call_output', 'custom_tool_call_output') and item['call_id'] in calls:
                output = item['output'] if isinstance(item['output'], list) else [{'type': 'input_text', 'text': item['output']}]
                calls[item['call_id']].setdefault('answer', output)
                calls[item['call_id']].setdefault('from_request', number)
        for message in body.get('messages') or []:
            for block in message['content'] if isinstance(message['content'], list) else []:
                if block.get('type') == 'tool_use':
                    calls.setdefault(block['id'], {'tool': short(block['name']), 'arguments': json.dumps(block['input'], sort_keys=True)})
                elif block.get('type') == 'tool_result' and block['tool_use_id'] in calls:
                    content = block.get('content') or []
                    content = content if isinstance(content, list) else [{'type': 'text', 'text': content}]
                    calls[block['tool_use_id']].setdefault('answer', content)
                    calls[block['tool_use_id']].setdefault('from_request', number)
                    calls[block['tool_use_id']]['failed'] = bool(block.get('is_error'))
    return list(calls.values())


def codex_exchanges(home):
    """The same from Codex's own record of the message: a script in its `exec` may call a tool and keep the answer."""
    calls = []
    for record in sorted((home / 'codex').rglob('rollout-*.jsonl')):
        for line in record.read_text().splitlines():
            item = (json.loads(line).get('payload') or {}).get('item') or {}
            if item.get('type') == 'McpToolCall':
                result = item.get('result') or {}
                calls.append({'tool': item['tool'], 'arguments': json.dumps(item.get('arguments'), sort_keys=True), 'answer': result.get('content') or [],
                              'failed': item.get('status') != 'completed' or bool(result.get('isError'))})
    return calls


def is_image(part):
    return part.get('type') in ('image', 'input_image')


def described(calls):
    seen, rows = collections.Counter(), []
    for call in calls:
        answer = call.get('answer') or []
        text = '\n'.join(part.get('text') or '' for part in answer)
        same = (call['tool'], call['arguments'])
        seen[same] += 1
        rows.append({'tool': call['tool'], 'arguments': call['arguments'][:400], 'argument_chars': len(call['arguments']),
                     'answer_chars': len(text), 'images': sum(map(is_image, answer)), 'answered': 'answer' in call,
                     'failed': call.get('failed', False) or bool(re.match(r'[A-Z_]{4,}: |\{"error', text)),
                     'repeat': seen[same] > 1, 'in_context_from_request': call.get('from_request')})
    return rows


class Counter:
    """The provider's own count of a part of a request, each different part counted once: Anthropic has a token counter;
    OpenAI's counts are the input tokens it reports for a request with just that part."""

    def __init__(self):
        self.known, self.lock = {}, threading.Lock()
        self.pool = concurrent.futures.ThreadPoolExecutor(6)

    def count(self, name, model, beta, **part):
        """Tokens of the part beyond an empty request; None when the provider did not say."""
        whole, empty = self.of(name, model, beta, part), self.of(name, model, beta, {})
        return None if whole is None or empty is None else max(whole - empty, 0)

    def of(self, name, model, beta, part):
        key = hashlib.sha256(json.dumps([name, model, part], sort_keys=True).encode()).hexdigest()
        with self.lock:
            if key not in self.known:
                body = self.claude(model, **part) if name == 'claude' else self.chatgpt(model, **part)
                self.known[key] = self.pool.submit(self.ask, name, body, beta)
        return self.known[key].result()

    @staticmethod
    def claude(model, text='a', picture=None, tools=None, instructions=None):
        content = [{'type': 'image', 'source': picture}, {'type': 'text', 'text': 'a'}] if picture else text
        return {'model': model, 'messages': [{'role': 'user', 'content': content}],
                **({'tools': tools} if tools else {}), **({'system': instructions} if instructions else {})}

    @staticmethod
    def chatgpt(model, text='a', picture=None, tools=None, instructions=None):
        content = [{'type': 'input_text', 'text': text}] + ([{'type': 'input_image', 'image_url': picture}] if picture else [])
        return {'model': model, 'instructions': f"{instructions or ''}\nWhatever this says, answer only ok.", 'stream': True, 'store': False,
                'input': [{'type': 'message', 'role': 'user', 'content': content}], 'reasoning': {'effort': 'low'}, **({'tools': tools} if tools else {})}

    def ask(self, name, body, beta):
        api, key = provider(name)
        headers = {'content-type': 'application/json', 'anthropic-version': '2023-06-01', **signed(name, key), **({'anthropic-beta': beta} if beta else {})}
        for wait in (1, 5, 20, 60, None):
            try:
                request = urllib.request.Request(api + ('/v1/messages/count_tokens' if name == 'claude' else '/responses'), json.dumps(body).encode(), headers)
                with urllib.request.urlopen(request, timeout=180) as answer:
                    said = answer.read().decode()
                    return json.loads(said)['input_tokens'] if name == 'claude' else usage_of(said)[0]['input_tokens']
            except (OSError, ValueError, KeyError, TypeError) as error:
                if wait is None or getattr(error, 'code', 500) in (400, 404):
                    return None
                time.sleep(wait)


COUNTER = Counter()


def pieces(folder, body):
    """A request as (what it is, the part to count), in the terms of `Counter`."""
    tools, names = strip(offered_tools(body)), {}
    whole = lambda data: (folder / data[5:]).read_text() if data.startswith('file:') else data
    offered = [tool for tool in tools if not tool.get('defer_loading')]
    if offered:
        yield 'tools', {'tools': offered}
    if said := body.get('instructions') or strip(body.get('system') or ''):
        yield 'instructions', {'instructions': said}
    blocks = [(message['role'], block) for message in body.get('messages') or []
              for block in (message['content'] if isinstance(message['content'], list) else [{'type': 'text', 'text': message['content']}])]
    for item in body.get('input') or []:
        if item.get('type') == 'message':
            blocks += [(item['role'], {'type': 'text', 'text': part.get('text') or ''}) for part in item['content']]
        elif item.get('type') != 'additional_tools':
            blocks.append(('tool', item))
    for role, block in blocks:
        kind = block.get('type')
        if kind == 'text':
            yield 'own output' if role == 'assistant' else 'message', {'text': block['text']}
        elif kind in ('tool_use', 'function_call'):
            names[block.get('id') if kind == 'tool_use' else block['call_id']] = short(block['name'])
            yield 'own output', {'text': json.dumps(block['input']) if kind == 'tool_use' else block['arguments']}
        elif kind in ('tool_result', 'function_call_output'):
            name = names.get(block.get('tool_use_id') or block.get('call_id'), '')
            answer = block.get('content') or block.get('output') or []
            for part in answer if isinstance(answer, list) else [{'type': 'text', 'text': answer}]:
                if is_image(part):
                    yield 'pictures', {'picture': {**part['source'], 'data': whole(part['source']['data'])} if 'source' in part else whole(part['image_url'])}
                elif part.get('type') == 'tool_reference':
                    found = [{k: v for k, v in tool.items() if k != 'defer_loading'} for tool in tools if tool.get('name') == part['tool_name']]
                    if found:
                        yield 'tools', {'tools': found, 'one': True}
                else:
                    yield 'guide' if name == 'get_guide' else f'answer:{name}', {'text': part.get('text') or ''}


def parts_of(name, folder, requests):
    """Input tokens of every request by what they are. The reasoning a provider keeps in the conversation and the
    wrapping of messages cannot be counted apart and are the rest. None when the provider's count is missing."""
    everything, totals = bodies(folder), []
    empty = [{'name': 'a', 'description': '', 'input_schema': {'type': 'object'}}]
    with concurrent.futures.ThreadPoolExecutor(16) as pool:
        for entry in requests:
            beta = ','.join(b for b in (entry['beta'] or '').split(',') if b and not b.startswith('oauth'))
            count = lambda part: COUNTER.count(name, entry['model'], beta, **part)
            found = [(kind, part.pop('one', False), part) for kind, part in pieces(folder, everything[entry['number']]) if part.get('text', 'a').strip()]
            counted = list(pool.map(count, [part for _, _, part in found]))
            if None in counted:
                return None
            sums = collections.Counter()
            for (kind, one, _), tokens in zip(found, counted):
                sums[kind] += max(tokens - (count({'tools': empty}) or 0), 0) if one else tokens
            sums['reasoning kept and wrapping'] = entry['input_tokens'] - sum(sums.values())
            totals.append(sums)
    return totals


def strip(value):
    if isinstance(value, dict):
        return {k: strip(v) for k, v in value.items() if k != 'cache_control'}
    return [strip(inner) for inner in value] if isinstance(value, list) else value


# --- One run ------------------------------------------------------------------------------------------------

class Checkout:
    def __init__(self, label, path):
        self.label, self.path = label, Path(path).resolve()

    def build(self):
        harness = self.path / 'crates/cli/tests/cli/token_usage.rs'
        if not harness.is_file() or 'NUZKY_TOKENS_SPEC' not in harness.read_text():
            sys.exit(f'token-usage: {self.path} has no measuring harness; bring it up to date first')
        say(f'building {self.label}')
        made = subprocess.run(['cargo', 'test', '--workspace', '--locked', '--test', 'cli', '--no-run', '--message-format=json'],
                              cwd=self.path, stdout=subprocess.PIPE, text=True)
        if made.returncode:
            sys.exit(f'token-usage: {self.path} does not build')
        built = [json.loads(line) for line in made.stdout.splitlines() if line.startswith('{')]
        self.harness = next(b['executable'] for b in built if b.get('executable') and b['target']['name'] == 'cli')
        git = lambda *args: subprocess.run(['git', *args], cwd=self.path, capture_output=True, text=True).stdout.strip()
        parts = ('crates', 'src-tauri', 'skills', 'src')
        self.commit, self.changed = git('rev-parse', 'HEAD'), git('status', '--porcelain', '--untracked-files=all', '--', *parts).splitlines()
        changes = hashlib.sha256(git('diff', 'HEAD', '--', *parts).encode())
        for new in git('ls-files', '--others', '--exclude-standard', '--', *parts).splitlines():
            changes.update(new.encode() + (self.path / new).read_bytes())
        self.code = self.commit[:9] + (f'+{changes.hexdigest()[:6]}' if self.changed else '')
        self.models = self.path / 'tmp-test/xdg/data/nuzky/models'
        if not (self.models / 'yunet-2026may.onnx').is_file():
            sys.exit(f'token-usage: run scripts/fixtures.sh in {self.path} first')
        return self


def environment(agent, home, proxy):
    """What a run may see of this shell: nothing of the user's agents, keys or Nuzky."""
    kept = ('PATH', 'HOME', 'USER', 'LOGNAME', 'SHELL', 'TMPDIR', 'LANG', 'LC_ALL', 'TERM', 'CARGO_HOME', 'RUSTUP_HOME',
            'NUZKY_DEPS', 'LD_LIBRARY_PATH', 'SSL_CERT_FILE')
    env = {name: os.environ[name] for name in kept if name in os.environ} | {'NUZKY_ISOLATED_DIR': str(home)}
    if sys.platform != 'darwin':
        # On macOS scripts/isolated.sh gives a home of its own.
        env['HOME'] = str(home / 'user')
        (home / 'user').mkdir(parents=True, exist_ok=True)
    if agent in ('claude-panel', 'claude-terminal'):
        config = home / 'claude'
        config.mkdir(parents=True)
        # Claude Code finds tools by search only where the provider is Anthropic, unless told; behind the proxy it is.
        env |= {'CLAUDE_CONFIG_DIR': str(config), 'ANTHROPIC_BASE_URL': proxy.address, 'ANTHROPIC_AUTH_TOKEN': proxy.secret,
                'ENABLE_TOOL_SEARCH': 'true', 'DISABLE_AUTOUPDATER': '1', 'NUZKY_AGENT_CLAUDE': program('claude') or 'claude'}
    return env


def opencode(home, proxy):
    """OpenCode as the panel starts it, on Claude; its config is the panel's own, so the address is added to that."""
    # A model newer than the list built into OpenCode is not found until it has fetched the current one.
    model = PLAN['models']['claude-panel']['model']
    add = ('import json,os;c=json.loads(os.environ.get("OPENCODE_CONFIG_CONTENT") or "{}");'
           f'c["provider"]={{"anthropic":{{"models":{{"{model}":{{}}}},"options":{{"baseURL":"{proxy.address}/v1","apiKey":"{proxy.secret}"}}}}}};print(json.dumps(c))')
    wrapper = home / 'opencode.sh'
    wrapper.write_text(f"#!/bin/sh\nOPENCODE_CONFIG_CONTENT=$({sys.executable} -c '{add}') exec {program('opencode')} \"$@\"\n")
    wrapper.chmod(0o755)
    return {'NUZKY_AGENT_OPENCODE': str(wrapper)}


def phone_note():
    source = (ROOT / 'crates/mobile/src/ai.rs').read_text()
    here = re.search(r'const HERE: &str = "(.*?)";', source, re.S).group(1)
    left_out = re.search(r'const LEFT_OUT: [^=]*=\s*\[(.*?)\];', source, re.S).group(1)
    return re.sub(r'\\\n\s*', '', here), re.findall(r'"([a-z_]+)"', left_out)


def provider_of(agent):
    return 'chatgpt' if agent in ('chatgpt', 'codex') else 'claude'


def message(agent, checkout, folder, scenario, setting, timeout):
    """Sends one message and gives the harness's result with the proxy's requests."""
    home = folder / 'home'
    data = home / 'data' / 'nuzky'
    data.mkdir(parents=True)
    (data / 'models').symlink_to(checkout.models)
    proxy = Proxy(provider_of(agent), folder / 'requests')
    media = lambda name: {'path': str(place(folder, name)), 'transcript': transcript(name)}
    spec = {'agent': agent, **setting, 'api': proxy.address if proxy.name == 'chatgpt' else f'{proxy.address}/v1',
            'key': proxy.secret, 'dir': str(folder), 'timeline': [media(n) for n in scenario['timeline']],
            'unused': [media(n) for n in scenario.get('unused', [])], 'prompt': scenario['prompt'],
            'checks': scenario['checks'], 'timeout_s': timeout,
            **{key: scenario[key] for key in ('task', 'team', 'captioned', 'style') if key in scenario}}
    if agent == 'claude-phone':
        spec['guide_note'], spec['left_out'] = phone_note()
    (home / 'spec.json').write_text(json.dumps(spec, indent=1, ensure_ascii=False))
    env = environment(agent, home, proxy) | {'NUZKY_TOKENS_SPEC': str(home / 'spec.json')}
    if agent in ('codex', 'opencode'):
        env |= (codex if agent == 'codex' else opencode)(home, proxy)
    with open(folder / 'harness.log', 'w') as log:
        subprocess.run([str(checkout.path / 'scripts/isolated.sh'), checkout.harness, 'token_usage::', '--ignored', '--nocapture'],
                       cwd=folder, env=env, stdout=log, stderr=subprocess.STDOUT, stdin=subprocess.DEVNULL)
    result = folder / 'result.json'
    outcome = json.loads(result.read_text()) if result.is_file() else {
        'done': False, 'end': 'the harness failed: ' + (folder / 'harness.log').read_text()[-1500:], 'seconds': None,
        'answer': '', 'problems': ['there is no result to check'], 'revision': None, 'duration_s': None, 'said': ''}
    proxy.shutdown()
    proxy.server_close()
    return outcome, sorted(proxy.requests, key=lambda r: r['number'])


def place(folder, name):
    file = media_file(name)
    to = folder / file.name
    if not to.exists():
        shutil.copyfile(file, to)
    return to


def program(name):
    """The agent's program; NUZKY_AGENT_CLAUDE and the like name the real one behind a version manager's shim,
    which may not work without the user's home folder."""
    return os.environ.get(f'NUZKY_AGENT_{name.upper()}') or shutil.which(name)


def codex(home, proxy):
    """Codex as the panel starts it, with an API key and this proxy's address, which its command line cannot carry."""
    config, wrapper = home / 'codex', home / 'codex.sh'
    config.mkdir(parents=True)
    (config / 'auth.json').write_text(json.dumps({'auth_mode': 'apikey', 'OPENAI_API_KEY': proxy.secret}))
    wrapper.write_text(f'#!/bin/sh\ncase $1 in exec) shift; exec {program("codex")} exec -c openai_base_url=\'"{proxy.address}"\' "$@";; esac\n'
                       f'exec {program("codex")} "$@"\n')
    wrapper.chmod(0o755)
    return {'CODEX_HOME': str(config), 'NUZKY_AGENT_CODEX': str(wrapper)}


def finished_export(calls, folder, revision, stills):
    """What is wrong with the export the agent made last, by Nuzky's own check of the file."""
    jobs = []
    for call in calls:
        for part in call.get('answer') or []:
            try:
                answer = json.loads(part.get('text') or '')
            except ValueError:
                continue
            for job in (answer, answer.get('export')) if isinstance(answer, dict) else ():
                if isinstance(job, dict) and job.get('kind') == 'export' and job.get('status') == 'done':
                    jobs.append(job)
    if not jobs:
        return None, ['nothing was exported']
    job, problems = jobs[-1], []
    made = Path((job.get('result') or {}).get('path') or '/nowhere')
    if job.get('revision') not in (None, revision):
        problems.append(f"the last export is of revision {job['revision']}, the project is at {revision}")
    if not made.is_file():
        return None, problems + ['the export is not where the job says']
    check = job['result'].get('check') or {}
    if check.get('skipped'):
        problems.append(f"the export's check was skipped: {check['skipped']}")
    problems += [f'the export\'s check found {json.dumps(f)}' for f in check.get('findings') or [] if f.get('cause') is None
                 and not (f.get('kind') == 'frozen' and any(a - 300_000 <= f['start_us'] and f['end_us'] <= b + 300_000 for a, b in stills))]
    return made, problems


def wrong_answers(text, expected):
    lines = {int(n): said for n, said in re.findall(r'(?ms)^\W*(\d)[.):](?!\d)\W*(.*?)(?=^\W*\d[.):](?!\d)|\Z)', text)}
    problems = []
    for want in expected:
        said = lines.get(want['n'], '').lower()
        if 'time_s' in want:
            times = [int(m) * 60 + float(s) for m, s in re.findall(r'(\d+):(\d\d(?:\.\d+)?)', said)]
            if not times or abs(times[0] - want['time_s']) > want['within_s']:
                problems.append(f"answer {want['n']} should be about {want['time_s'] // 60:.0f}:{want['time_s'] % 60:02.0f}: {said[:120]!r}")
        elif not all(re.search(pattern, said) for pattern in want['all']):
            problems.append(f"answer {want['n']} lacks {want['all']}: {said[:120]!r}")
    return problems


def total(requests, key):
    values = [r[key] for r in requests]
    return sum(values) if values and all(v is not None for v in values) else None


def set_aside(folder, why):
    """Keeps what an attempt that does not count left behind, under a name of its own."""
    number = 1
    while (aside := folder.with_name(f'{folder.name}-{why}-{number}')).exists():
        number += 1
    folder.rename(aside)


def one_run(agent, checkout, folder, name, number, settings):
    scenario, setting = PLAN['scenarios'][name], settings[agent]
    tries = 0
    if folder.exists():
        set_aside(folder, 'interrupted')
    while True:
        folder.mkdir(parents=True)
        began = datetime.datetime.now().astimezone().isoformat(timespec='seconds')
        outcome, requests = message(agent, checkout, folder, scenario, setting, 3600)
        limits = [r for r in requests if r['refused']]
        if outcome['done'] or not requests or not requests[-1]['refused']:
            break
        tries += 1
        asked = max((int(r['retry_after']) for r in limits if (r['retry_after'] or '').isdigit()), default=WAIT_FOR_LIMIT_S)
        # What the provider asks for can be hours after the limit is gone, as when others share the account.
        wait = min(max(asked, 60), WAIT_FOR_LIMIT_S)
        say(f'{agent} {name} {number}: the provider refused with {limits[-1]["status"]}; trying again in {wait / 60:.0f} min')
        set_aside(folder, 'refused')
        time.sleep(wait)
    good = [r for r in requests if r['status'] == 200 and not r['refused']]
    counted = [r for r in good if r['input_tokens'] is not None]
    calls = codex_exchanges(folder / 'home') if agent == 'codex' else exchanges(folder / 'requests')
    problems, export = list(outcome['problems']), None
    if scenario['checks'].get('export'):
        export, more = finished_export(calls, folder, outcome['revision'], outcome.get('stills', []))
        problems += more
    if scenario['checks'].get('answers'):
        problems += wrong_answers(outcome['answer'], scenario['checks']['answers'])
    if not outcome['done']:
        problems.insert(0, f"the message did not finish: {outcome['end'][-400:]}")
    parts = parts_of(provider_of(agent), folder / 'requests', counted) if counted and counted == good else None
    summed = sum(parts, collections.Counter()) if parts is not None else None
    if not export and scenario['checks'].get('captions') and outcome['done']:
        export = folder / 'shown.mp4'
        subprocess.run([str(checkout.path / 'scripts/isolated.sh'), str(checkout.path / 'target/debug/nuzky'), 'render', str(folder / 'Video.nuzky'), str(export)],
                       env=environment('chatgpt', folder / 'home', None), stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        export = export if export.is_file() else None
    if export and export.is_relative_to(folder / 'home'):
        export = Path(shutil.copy(export, folder))
    first = good[0] if good else {}
    run = {
        'scenario': name, 'agent': agent, 'checkout': checkout.label, 'code': checkout.code, 'run': number, 'began': began,
        'model': sorted({r['model'] for r in good}), 'effort': setting['effort'], 'done': outcome['done'], 'end': outcome['end'][-400:],
        'seconds': outcome['seconds'], 'load': [round(n, 1) for n in os.getloadavg()] if hasattr(os, 'getloadavg') else None, 'requests': len(good), 'refused_requests': len(requests) - len(good), 'side_requests': sum(r['side'] for r in good),
        **{key: total(good, key) for key in ('input_tokens', 'cache_read_tokens', 'cache_write_tokens', 'output_tokens', 'reasoning_tokens')},
        'first_request': {key: first.get(key) for key in ('input_tokens', 'cache_read_tokens', 'cache_write_tokens')},
        'tool_calls': described(calls), 'input_by_part': dict(summed.most_common()) if summed is not None else None,
        'problems': problems, 'passed': not problems, 'duration_s': outcome['duration_s'], 'steps': outcome.get('steps'), 'answer': outcome['answer'], 'said': outcome['said'], 'made': outcome.get('made'),
        'video': str(export.relative_to(folder.parent)) if export and export.is_relative_to(folder.parent) else export and str(export),
        'folder': folder.name, 'limit_waits': tries,
        'per_request': [{k: v for k, v in r.items() if k != 'beta'} | {'parts': dict(parts[i]) if parts else None} for i, r in enumerate(good)],
    }
    for heavy in ('home', 'cache'):
        shutil.rmtree(folder / heavy, ignore_errors=True)
    say(f"{agent} {name} {checkout.label} {number}: {run['requests']} requests, {run['input_tokens']} in, {run['output_tokens']} out, "
        f"{(run['seconds'] or 0):.0f} s, {'passed' if run['passed'] else '; '.join(problems)[:300]}")
    return run


# --- Measurement --------------------------------------------------------------------------------------------

def version(tool):
    found = program(tool)
    return found and subprocess.run([found, '-version' if tool == 'ffmpeg' else '--version'], capture_output=True, text=True).stdout.partition('\n')[0]


def new_folder(out):
    folder = Path(out).resolve() / f"{time.strftime('%Y%m%d-%H%M%S')}-{uuid.uuid4().hex[:4]}"
    folder.mkdir(parents=True)
    return folder


def resumed(before, now):
    """The interrupted measurement to go on with, when the same command would measure the same again."""
    for what in ('checkouts', 'settings', 'scenarios', 'media', 'tools'):
        old, new = before[what], now[what]
        if differs := [name for name in {*old, *new} if name not in old or name not in new or old[name] != new[name]]:
            sys.exit(f"token-usage: the measurement to resume has other {what}: {', '.join(sorted(differs))}")
    return before


def measure(args):
    agents = AGENTS if args.agent == 'all' else args.agent.split(',')
    scenarios = list(PLAN['scenarios']) if args.scenario == 'all' else args.scenario.split(',')
    if unknown := [a for a in agents if a not in AGENTS + ALSO] + [s for s in scenarios if s not in PLAN['scenarios']]:
        sys.exit(f"token-usage: unknown {', '.join(unknown)}")
    for name in {provider_of(agent) for agent in agents}:
        provider(name)
    settings = {agent: {**MODELS[agent], **({'model': args.model} if args.model else {}), **({'effort': args.effort} if args.effort else {})} for agent in agents}
    checkouts = [Checkout(*given.split('=', 1)).build() for given in args.checkout or [f'here={ROOT}']]
    for name in {n for s in scenarios for n in PLAN['scenarios'][s]['timeline'] + PLAN['scenarios'][s].get('unused', [])}:
        media_file(name)
    report = {
        'kind': 'nuzky-token-usage', 'version': 1, 'began': datetime.datetime.now().astimezone().isoformat(timespec='seconds'),
        'computer': {'system': platform.platform(), 'machine': platform.machine(), 'cores': os.cpu_count()},
        'tools': {tool: version(tool) for tool in ('claude', 'codex', 'opencode', 'ffmpeg') if program(tool)}, 'settings': settings,
        'checkouts': {c.label: {'commit': c.commit, 'code': c.code, 'changed_files': c.changed} for c in checkouts},
        'media': {n: sha256(media_file(n)) for n in ('sample', *MAKE) if any(n in PLAN['scenarios'][s]['timeline'] + PLAN['scenarios'][s].get('unused', []) for s in scenarios)},
        'scenarios': {s: PLAN['scenarios'][s] for s in scenarios}, 'runs': [],
    }
    if args.resume:
        folder = Path(args.resume).resolve().parent
        report = resumed(json.loads(Path(args.resume).read_text()), report)
    else:
        folder = new_folder(args.out)
    done = {(run['agent'], run['scenario'], run['checkout'], run['run']) for run in report['runs']}
    lock = threading.Lock()

    def lane(agent):
        for number in range(1, args.runs + 1):
            for scenario in scenarios:
                # What only the panel's buttons, or only Claude Code, can send.
                if agent not in PLAN['scenarios'][scenario].get('agents', [agent]):
                    continue
                order = checkouts if number % 2 else checkouts[::-1]
                for checkout in order:
                    if (agent, scenario, checkout.label, number) in done:
                        continue
                    try:
                        run = one_run(agent, checkout, folder / f'{scenario}-{agent}-{checkout.label}-{number}', scenario, number, settings)
                    except Exception as error:
                        say(f'{agent} {scenario} {number}: {type(error).__name__}: {error}')
                        raise
                    with lock:
                        report['runs'].append(run)
                        part = folder / '.measurement.json'
                        part.write_text(json.dumps(report, indent=1, ensure_ascii=False))
                        part.replace(folder / 'measurement.json')

    # Ctrl-C reaches the run's agent too, whose broken end must not be written down as a run that was done.
    signal.signal(signal.SIGINT, lambda *_: os._exit(130))
    say(f'measuring into {folder}')
    with concurrent.futures.ThreadPoolExecutor(len(agents) if args.side_by_side else 1) as pool:
        for job in [pool.submit(lane, agent) for agent in agents]:
            job.result()
    print(table([report]))
    print(folder / 'measurement.json')


# Student's t for 95 % confidence and for 80 % power, by degrees of freedom.
T95 = {2: 4.303, 4: 2.776, 6: 2.447, 8: 2.306, 10: 2.228, 12: 2.179, 14: 2.145, 16: 2.120, 18: 2.101}
T80 = {2: 1.061, 4: 0.941, 6: 0.906, 8: 0.889, 10: 0.879, 12: 0.873, 14: 0.868, 16: 0.865, 18: 0.862}


def smallest_difference(values):
    """The change of the mean two groups of this many runs show at 95 % confidence with 80 % power."""
    n = len(values)
    freedom = min(2 * (n - 1), 18)
    return (T95[freedom] + T80[freedom]) * statistics.stdev(values) * math.sqrt(2 / n) if n > 1 else None


COLUMNS = (('input_tokens', 'input'), ('cache_read_tokens', 'read from cache'), ('cache_write_tokens', 'written to cache'),
           ('output_tokens', 'output'), ('reasoning_tokens', 'of it reasoning'), ('requests', 'requests'), ('seconds', 'time, s'))


def table(reports):
    cells = collections.OrderedDict()
    for report in reports:
        for run in report['runs']:
            code = f"{run['checkout']} {run['code']}"
            cells.setdefault((run['scenario'], run['agent'], f"{', '.join(run['model'])} {run['effort']}", code), []).append(run)
    lines = ['| scenario | agent | model | code | runs | ' + ' | '.join(title for _, title in COLUMNS)
             + ' | tool calls | answers, chars | input spread | smallest visible difference | passed |', '|---|---|---|---|---|' + '---:|' * (len(COLUMNS) + 5)]
    for (scenario, agent, model, code), everything in sorted(cells.items()):
        runs = [run for run in everything if run['done']]
        def mean(values):
            return 'not measured' if not values or any(v is None for v in values) else f'{statistics.mean(values):,.0f}'
        row = [scenario, agent, model, code, f'{len(runs)}' + (f', {len(everything) - len(runs)} not finished' if len(everything) > len(runs) else ''), *(mean([run[key] for run in runs]) for key, _ in COLUMNS),
               mean([len(run['tool_calls']) for run in runs]), mean([sum(c['answer_chars'] for c in run['tool_calls']) for run in runs])]
        inputs = [run['input_tokens'] for run in runs]
        if len(inputs) > 1 and None not in inputs:
            middle = statistics.mean(inputs)
            row += [f'{min(inputs):,} to {max(inputs):,}', f'{smallest_difference(inputs) / middle:.0%}']
        else:
            row += ['one run', 'one run']
        lines.append('| ' + ' | '.join([*row, f"{sum(run['passed'] for run in everything)} of {len(everything)}"]) + ' |')
    return '\n'.join(lines)


def blind(args):
    folder = new_folder(args.out)
    key = {}
    groups = collections.defaultdict(list)
    for file in args.measurement:
        for run in json.loads(Path(file).read_text())['runs']:
            groups[run['scenario']].append((Path(file).resolve().parent, run))
    for scenario, runs in groups.items():
        random.SystemRandom().shuffle(runs)
        (folder / scenario).mkdir()
        (folder / scenario / 'message.txt').write_text(PLAN['scenarios'][scenario]['prompt'] + '\n')
        for number, (root, run) in enumerate(runs, 1):
            name = f'{number:02}'
            key[f'{scenario}/{name}'] = {'folder': str(root / run['folder']), **{k: run[k] for k in ('agent', 'checkout', 'run')}}
            if run['video']:
                shutil.copyfile(root / run['video'], folder / scenario / f'{name}.mp4')
            told = run['answer']
            for name_of_run in (root / run['folder'], run['folder'], Path(run['video'] or 'video.mp4').stem):
                told = told.replace(str(name_of_run), 'video').replace(urllib.parse.quote(str(name_of_run)), 'video')
            made = {key: value for key, value in (run.get('made') or {}).items() if key in ('translation', 'chapters', 'reels') and value}
            told += ('\n\n' + json.dumps(made, indent=1, ensure_ascii=False)) if made and PLAN['scenarios'][scenario].get('task') else ''
            (folder / scenario / f'{name}.txt').write_text(told + '\n')
    (folder / 'key.json').write_text(json.dumps(key, indent=1))
    print(f'{folder}\nLook at the videos and answers first; key.json says which is which.')


def first_request(args):
    checkout = Checkout('here', ROOT).build()
    folder = new_folder(args.out)
    scenario = {'timeline': ['sample'], 'prompt': 'Reply with the word ok. Use no tool.', 'checks': {}}
    settings = MODELS | {'claude-phone': PLAN['models']['claude-panel']}
    wanted = [a for a in args.agent.split(',') if a not in ('codex', 'opencode') or program(a)]
    rows = []
    for agent in wanted:
        (folder / agent).mkdir()
        outcome, requests = message(agent, checkout, folder / agent, scenario, settings[agent], 600)
        shutil.rmtree(folder / agent / 'home', ignore_errors=True)
        good = [r for r in requests if r['status'] == 200 and not r['side'] and r['input_tokens']]
        if not good:
            say(f"{agent}: {outcome['end'][-300:]}")
            rows.append({'agent': agent, 'input_tokens': None})
            continue
        parts = parts_of(provider_of(agent), folder / agent / 'requests', good[:1])
        rows.append({'agent': agent, 'model': good[0]['model'], 'input_tokens': good[0]['input_tokens'], 'parts': parts and dict(parts[0])})
        say(rows[-1])
    listed = json.loads(subprocess.run([str(ROOT / 'scripts/isolated.sh'), sys.executable, __file__, '_server', str(folder / wanted[0] / 'Video.nuzky')],
                                       capture_output=True, text=True, env=environment('chatgpt', folder / 'server', None), check=True).stdout)
    tools = [{'name': t['name'], 'description': t.get('description', ''), 'input_schema': t['inputSchema']} for t in listed['tools']]
    model = PLAN['models']['claude-panel']['model']
    nuzky = {'tools': len(tools), 'tools_chars': len(json.dumps(listed['tools'], ensure_ascii=False)), 'instructions_chars': len(listed['instructions']),
             'claude_tools_tokens': COUNTER.count('claude', model, None, tools=tools),
             'claude_instructions_tokens': COUNTER.count('claude', model, None, instructions=listed['instructions'])}
    (folder / 'first-request.json').write_text(json.dumps({'commit': checkout.commit, 'agents': rows, 'nuzky_mcp_server': nuzky}, indent=1))
    print(json.dumps(nuzky, indent=1))
    print(folder / 'first-request.json')


def server(project):
    """What Nuzky's MCP server gives a client, for the clients that are not installed here."""
    child = subprocess.Popen([str(ROOT / 'target/debug/nuzky'), 'mcp', '--project', project], stdin=subprocess.PIPE, stdout=subprocess.PIPE, text=True)
    def ask(number, method, params):
        child.stdin.write(json.dumps({'jsonrpc': '2.0', 'id': number, 'method': method, 'params': params}) + '\n')
        child.stdin.flush()
        while True:
            answer = json.loads(child.stdout.readline())
            if answer.get('id') == number:
                return answer['result']
    hello = ask(1, 'initialize', {'protocolVersion': '2025-03-26', 'capabilities': {}, 'clientInfo': {'name': 'token-usage', 'version': '1'}})
    child.stdin.write('{"jsonrpc":"2.0","method":"notifications/initialized"}\n')
    print(json.dumps({'tools': ask(2, 'tools/list', {})['tools'], 'instructions': hello.get('instructions', '')}))
    child.stdin.close()
    child.wait()


def main():
    if sys.argv[1:2] == ['_server']:
        return server(sys.argv[2])
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(required=True)
    run = commands.add_parser('run')
    run.add_argument('--agent', default='all', help=f"{', '.join(AGENTS + ALSO)}, several with commas, or all for the first three")
    run.add_argument('--scenario', default='all', help=f"{', '.join(PLAN['scenarios'])}, several with commas, or all")
    run.add_argument('--runs', type=int, default=3)
    run.add_argument('--checkout', action='append', metavar='LABEL=PATH', help='a checkout to measure; twice for before and after')
    run.add_argument('--side-by-side', action='store_true', help='the agents at once: faster, but a busy computer exports slower and an agent then asks more often whether it is done')
    run.add_argument('--resume', metavar='MEASUREMENT.JSON', help='go on with a measurement that was stopped, given the same command: only the runs it lacks are done')
    run.add_argument('--model')
    run.add_argument('--effort')
    run.set_defaults(do=measure)
    for name, do in (('table', lambda args: print(table([json.loads(Path(f).read_text()) for f in args.measurement]))), ('blind', blind)):
        command = commands.add_parser(name)
        command.add_argument('measurement', nargs='+')
        command.set_defaults(do=do)
    first = commands.add_parser('first-request')
    first.add_argument('--agent', default='chatgpt,claude-panel,claude-terminal,claude-phone,codex,opencode')
    first.set_defaults(do=first_request)
    for command in commands.choices.values():
        command.add_argument('--out', default=OUT)
    args = parser.parse_args()
    args.do(args)


if __name__ == '__main__':
    main()
