"""An agent that puts the speaker in a 3D scene while the person models are missing: its edit answers at once, the app asks
the user, and the question ends with Not now, with a cancelled job and with the agent's end."""
import json, re, time

from e2e.graphics import SAMPLE, STAGE, without_models
from e2e.harness import Bridge, flow, wait

DIALOG = 'dialog[aria-labelledby="vision-model-title"]'


def dialog(r):
    return r.s.run("const d = document.querySelector(arguments[0]); return {open: !!d?.open, text: d?.innerText ?? ''};", DIALOG)


def ask(bridge, tool, arguments, within=70):
    """What the tool answered, as text, whether it is an error and how long it took."""
    started = time.time()
    bridge.id += 1
    bridge.send({'jsonrpc': '2.0', 'id': bridge.id, 'method': 'tools/call', 'params': {'name': tool, 'arguments': arguments}})
    while (message := json.loads(bridge.lines.get(timeout=within))).get('id') != bridge.id:
        pass
    result = message.get('result', {})
    text = json.dumps(result.get('structuredContent') or message.get('error') or [c.get('text', '')[:1500] for c in result.get('content', [])], ensure_ascii=False)
    return {'text': text, 'error': 'error' in message or bool(result.get('isError')), 'seconds': round(time.time() - started, 1),
            'data': result.get('structuredContent')}


def put_on_stage(bridge):
    run = bridge.call('begin_run', {'label': 'Put them on a stage'})['run_id']
    return run, ask(bridge, 'apply_edits', {'run_id': run, 'request_id': 'one', 'edits': [
        {'type': 'addGraphic', 'startUs': 1_000_000, 'durationUs': 1_000_000, 'scene': STAGE}]})


@flow('person-question', 'An agent puts the speaker in a 3D scene without the person models: the edit answers at once and the app asks', before=without_models)
def person_question(r):
    r.import_media(SAMPLE)
    r.add_clip(SAMPLE.name)
    asked = lambda: (d := dialog(r))['open'] and d
    bridge = Bridge(r, r.saved_project())
    run, answer = put_on_stage(bridge)
    r.check('the edit answers at once', not answer['error'] and answer['seconds'] < 5, answer)
    r.check('the app asks the user for the models', wait(asked, 10), dialog(r))
    time.sleep(0.4)
    r.shot('question')
    picture = ask(bridge, 'inspect_frames', {'times_us': [1_500_000]})
    r.check('the picture answers while nobody answered the question', picture['error'] and picture['seconds'] < 50, picture)
    r.check('it says the app is asking the user', 'the app is asking the user' in picture['text'], picture['text'])
    r.check('the question is still open', asked(), dialog(r))
    other = ask(bridge, 'get_state', {})
    r.check('other tools work meanwhile', not other['error'] and other['seconds'] < 5, other['seconds'])

    r.s.run("document.querySelector(arguments[0]).dispatchEvent(new Event('cancel'))", DIALOG)
    wait(lambda: not asked(), 5)
    picture = ask(bridge, 'inspect_frames', {'times_us': [1_500_000]})
    r.check('after Not now the picture says so at once', picture['error'] and 'MODEL_DECLINED' in picture['text'] and '3D scene' in picture['text'] and picture['seconds'] < 3, picture)
    flat = {**STAGE, 'three': {**STAGE['three'], 'objects': STAGE['three']['objects'][:1]}}
    clip = answer['data']['created'][0][0]
    change = ask(bridge, 'apply_edits', {'run_id': run, 'request_id': 'two', 'edits': [{'type': 'updateGraphic', 'clipId': clip, 'scene': flat}]})
    r.check('the agent takes the speaker out', not change['error'], change)
    picture = ask(bridge, 'inspect_frames', {'times_us': [1_500_000]})
    r.check('and sees its scene', not picture['error'], picture)
    r.check('nobody is asked again', not asked(), dialog(r))
    ask(bridge, 'end_run', {'run_id': run, 'action': 'discard'})
    bridge.close()

    bridge = Bridge(r, r.saved_project())
    run, answer = put_on_stage(bridge)
    r.check('another agent is asked for', wait(asked, 10), answer)
    job = re.search(r'as job (\w+)', ask(bridge, 'inspect_frames', {'times_us': [1_500_000]})['text'])[1]
    ask(bridge, 'job', {'job_id': job, 'action': 'cancel'})
    r.check('cancelling the job closes the question', wait(lambda: not asked(), 5), dialog(r))
    bridge.id += 1
    bridge.send({'jsonrpc': '2.0', 'id': bridge.id, 'method': 'tools/call', 'params': {'name': 'inspect_frames', 'arguments': {'times_us': [1_500_000]}}})
    r.check('a picture asks again', wait(asked, 10), dialog(r))
    started = time.time()
    bridge.process.kill()
    r.check('stopping the agent during the picture closes the question', wait(lambda: not asked(), 10), round(time.time() - started, 1))
    r.shot('stopped')
    r.check('no error toast', not r.errors(), r.errors())
