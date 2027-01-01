import time

from e2e.ai_panel import agent, alive, bridges, click, idle, panel, runs, send, setup
from e2e.harness import WINDOW, flow, wait
from e2e.home import resize

TEAM = """const t = window.__nuzky.agent.getState().items.findLast((i) => i.kind === 'team');
return t && {mode: t.mode, ended: t.endedAt !== null, members: t.members.map((m) => ({name: m.name, state: m.state, items: m.items.map((i) => i.kind)}))};"""
LOOKS = """const l = window.__nuzky.agent.getState().items.findLast((i) => i.kind === 'looks');
return l && {names: l.looks.map((x) => x.name), finished: l.looks.map((x) => x.finished), used: l.used?.version ?? null, versions: l.looks.map((x) => x.version)};"""
TITLES = """return window.__nuzky.store.getState().snap.project.tracks.flatMap((t) => t.clips).filter((c) => c.content.type === 'text')
  .sort((a, b) => a.startUs - b.startUs).map((c) => c.content.text);"""
TABS = "return [...document.querySelectorAll('[data-team-tabs] [role=tab]')].map((t) => [t.textContent.trim(), t.getAttribute('aria-selected')])"
CARDS = """return [...document.querySelectorAll('[data-team-tabs] [role=tab]')].map((c) => ({text: c.getAttribute('aria-label'), chosen: c.getAttribute('aria-selected') === 'true',
  picture: !!c.querySelector('img')?.naturalWidth}))"""
# The titles the project itself has, whatever the editor shows in its place, and those drawn on the timeline.
OWN = """const s = window.__nuzky.store.getState();
  return (s.own ?? s.snap).project.tracks.flatMap((t) => t.clips).filter((c) => c.content.type === 'text').map((c) => c.content.text);"""
DRAWN = "return [...document.querySelectorAll('section[aria-label=Timeline] [data-clip-id]')].map((c) => c.innerText).join(' ')"
ACTIONS = '[data-version-actions]'
MENU = '[role=menu][aria-label=Agents]'


def choose(r, count, mode):
    r.s.run("const b = document.querySelector('[data-team-menu]'); b.focus(); b.click()")
    wait(lambda: r.s.run('return !!document.querySelector(arguments[0])', MENU), 5)
    click(r, str(count), MENU)
    text = wait(lambda: (t := r.s.run('return document.querySelector(arguments[0])?.innerText', MENU)) and 'Split the work' in t and t, 5)
    click(r, mode, MENU)
    time.sleep(0.6)
    return text


def copies(r):
    folder = r.work / 'data/nuzky/agent-copies'
    return sorted(p.name for p in folder.iterdir()) if folder.exists() else []


def left(r):
    """What of the agents is still on the computer: their folders and processes."""
    pids = [run['pid'] for run in runs(r)] + [b['bridge'] for b in bridges(r)]
    return copies(r) + [pid for pid in pids if alive(pid)]


def titled(r, count):
    """Waits until `count` agents of this flow have put their titles in."""
    return wait(lambda: len(list((r.work / 'fake').glob('titled-*'))) >= count, 20)


def open_panel(r):
    r.s.run('document.body.focus()')
    r.key('j', ctrlKey=True)
    wait(lambda: panel(r) and r.s.run('return window.__nuzky.agent.getState().agents'), 10)


@flow('ai_team_looks', 'Three agents make three versions on copies of the project: each shows its work in a tab, one runs out of its '
      'limit, the versions are compared in the preview, one goes in and one Undo takes everything back', before=setup)
def ai_team_looks(r):
    open_panel(r)
    before = r.state()['tracks']
    r.shot('one-agent')
    price = choose(r, 3, 'Different looks')
    r.check('choosing three agents says before sending that they use more of the plan', 'about 3 to 6× as much of your Claude plan as one agent' in price, price)
    r.shot('menu')
    r.key('Escape')
    send(r, 'Make it nice until one runs out')
    r.check('the plan of the first agent never shows', wait(lambda: r.s.run(TEAM), 30) and 'nuzky-plan' not in panel(r)['text'] and '{' not in panel(r)['text'], panel(r)['text'])
    r.check('each agent has its tab', [t[0] for t in r.s.run(TABS)] == ['Spotlight', 'Magazine', 'Brick wall'], r.s.run(TABS))
    r.check('the project shows the shared cut and stays locked', r.s.run('return window.__nuzky.store.getState().aiRun') == 'Making 3 versions', r.s.run('return window.__nuzky.store.getState().aiRun'))
    r.check('each works on a copy of its own', wait(lambda: len(bridges(r)) >= 4, 15) and len(copies(r)) == 1, [bridges(r), copies(r)])
    forks = [run for run in runs(r) if '--fork-session' in run['argv']]
    first = runs(r)[0]
    r.check('they go on from what the first one read, each in a conversation of its own',
            len(forks) == 3 and len({f['session'] for f in forks} | {first['session']}) == 4
            and all(f['argv'][f['argv'].index('--resume') + 1] == first['session'] for f in forks), [f['argv'][-6:] for f in forks])
    r.check('the timeline and the preview show what the open agent has made so far, and the project stays as it was',
            wait(lambda: r.s.run(TITLES) == ['Spotlight'] and 'Spotlight' in r.s.run(DRAWN), 15) and r.s.run(OWN) == [], [r.s.run(TITLES), r.s.run(DRAWN), r.s.run(OWN)])
    r.check('each agent has a frame of its work', wait(lambda: all(c['picture'] for c in r.s.run(CARDS)), 15), r.s.run(CARDS))
    r.shot('working')
    r.s.run('window.__nuzky.store.getState().seek(1500000)')
    r.s.run("document.querySelectorAll('[data-team-tabs] [role=tab]')[1].click()")
    r.check('another tab shows the work of that agent at the same moment', wait(lambda: r.s.run(TITLES) == ['Magazine'] and 'Magazine' in r.s.run(DRAWN), 10)
            and r.s.run('return window.__nuzky.store.getState().timeUs') == 1500000, [r.s.run(TITLES), r.s.run(DRAWN)])
    send(r, 'Make it louder')
    r.check('a message meanwhile reaches the agents and leaves their tabs', wait(lambda: (r.work / 'fake/steered.jsonl').exists() and 'louder' in (r.work / 'fake/steered.jsonl').read_text(), 5)
            and len(r.s.run(TABS)) == 3, r.s.run(TABS))
    r.shot('working-second')
    r.check('the one that ran out says so while the others go on', wait(lambda: (t := r.s.run(TEAM)) and t['members'][2]['state'] == 'limit' and t['members'][1]['state'] in ('working', 'waiting'), 20), r.s.run(TEAM))
    wait(lambda: idle(r), 60)
    looks = r.s.run(LOOKS)
    r.check('all three versions are kept, the cut-short one marked', looks['names'] == ['Spotlight', 'Magazine', 'Brick wall'] and looks['finished'] == [True, True, False], looks)
    r.check('the lock of the project leaves no card of its own', 'Making 3' not in panel(r)['text'], panel(r)['text'])
    r.check('nor a notice', not any('Making 3' in t for t in r.s.run('return window.__nuzky.store.getState().toasts.map((t) => t.text)')), r.s.run('return window.__nuzky.store.getState().toasts.map((t) => t.text)'))
    r.check('the version of the agent watched last stays on the timeline to compare, and the project has the shared cut only',
            wait(lambda: r.s.run('return window.__nuzky.store.getState().comparing?.version') == looks['versions'][1], 10) and r.s.run(TITLES) == ['Magazine'] and r.s.run(OWN) == [], [r.s.run(TITLES), r.s.run(OWN)])
    r.check('nothing of the agents is left on the computer', wait(lambda: left(r) == [], 15), left(r))
    r.shot('ready')
    r.s.run('document.activeElement?.blur()')
    r.key('Escape')
    r.check('Esc shows the project again', wait(lambda: r.s.run(TITLES) == [] and r.state()['tracks'] != before, 5), r.s.run(TITLES))

    click(r, 'Compare')
    r.check('the versions show over the chat, each with its picture', wait(lambda: (c := r.s.run(CARDS)) and len(c) == 3 and all(x['picture'] for x in c), 30), r.s.run(CARDS))
    r.s.run('window.__nuzky.store.getState().seek(1500000)')
    r.shot('compare-first')
    r.check('Export, which would export the project, rests while a version plays', r.s.run("return [...document.querySelectorAll('header button')].find((b) => b.textContent.trim() === 'Export')?.getAttribute('aria-disabled')") == 'true')
    r.check('each version says what sets it apart', all('title' in c['text'] for c in r.s.run(CARDS)), r.s.run(CARDS))
    r.s.run('window.__nuzky.store.getState().togglePlay()')
    time.sleep(0.5)
    r.s.run("const t = document.querySelector('[data-team-tabs] [aria-selected=true]'); t.focus(); t.dispatchEvent(new KeyboardEvent('keydown', {key: 'ArrowRight', bubbles: true, cancelable: true}))")
    r.check('an arrow switches to the next version while it plays', wait(lambda: r.s.run(CARDS)[1]['chosen'], 5) and r.s.run('return window.__nuzky.store.getState().playing'), r.s.run(CARDS))
    r.s.run('window.__nuzky.api.pause()')
    r.s.run('window.__nuzky.store.getState().seek(1500000)')
    r.check('with its own timeline', wait(lambda: 'Magazine' in r.s.run(DRAWN), 5), r.s.run(DRAWN))
    r.s.run('document.activeElement?.blur()')
    r.key('ArrowRight')
    r.check('elsewhere the arrows move the playhead as ever', wait(lambda: r.s.run('return window.__nuzky.store.getState().timeUs') > 1500000, 5) and r.s.run(CARDS)[1]['chosen'])
    r.shot('compare-second')
    if resize(r, 1024, 640):
        r.shot('compare-small')
        fits = r.s.run("""const box = document.querySelector('aside[aria-label=AI]').getBoundingClientRect();
          return [...document.querySelectorAll('[data-team-tabs] [role=tab], [data-version-actions] button')].every((e) => { const b = e.getBoundingClientRect(); return b.left >= box.left && b.right <= box.right && b.bottom <= box.bottom; });""")
        r.check('the versions fit the smallest window', fits, fits)
        resize(r, *WINDOW)
    r.s.run("window.__nuzky.store.getState().edit({type: 'renameProject', name: 'x'})")
    r.check('nothing edits the project meanwhile', r.s.run("return window.__nuzky.store.getState().toasts.map((t) => t.text)")[-1:] == ['Use a version or keep the project as it is, then edit.'], r.s.run("return window.__nuzky.store.getState().toasts.map((t) => t.text)"))
    click(r, 'Use Magazine', ACTIONS)
    r.check('the version goes in', wait(lambda: r.s.run(TITLES) == ['Magazine'] and r.s.run(LOOKS)['used'] == looks['versions'][1], 10), [r.s.run(TITLES), r.s.run(LOOKS)])
    r.shot('used')
    r.s.run('document.activeElement?.blur()')
    r.key('z', ctrlKey=True)
    r.check('one Undo takes back the version and the cut', wait(lambda: r.state()['tracks'] == before, 10), r.s.run(TITLES))
    r.key('z', ctrlKey=True, shiftKey=True)
    wait(lambda: r.s.run(TITLES) == ['Magazine'], 10)
    send(r, 'numbered list')
    wait(lambda: idle(r), 20)
    r.check('the chat goes on with the agent whose version is in the project', runs(r)[-1]['argv'][runs(r)[-1]['argv'].index('--resume') + 1]
            == next(f['session'] for f in forks if '"Magazine"' in f['prompt']), runs(r)[-1]['argv'])
    r.check('the next message goes to one agent again', '[Nuzky] The user wants' not in runs(r)[-1]['prompt'] and '--fork-session' not in runs(r)[-1]['argv'], runs(r)[-1]['prompt'])

    send(r, 'Now keep one, discard one')
    wait(lambda: idle(r), 20)
    later = r.state()['tracks']
    click(r, 'Compare')
    wait(lambda: len(r.s.run(CARDS)) == 3, 10)
    r.s.run("document.querySelectorAll('[data-team-tabs] [role=tab]')[0].click()")
    wait(lambda: r.s.run(CARDS)[0]['chosen'], 5)
    click(r, 'Use Spotlight', ACTIONS)
    wait(lambda: 'Spotlight' in r.s.run(OWN), 10)
    r.check('a version put in after a later message leaves the card of that one', 'Add a caption' in panel(r)['text'], panel(r)['text'])
    r.s.run('document.activeElement?.blur()')
    r.key('z', ctrlKey=True)
    r.check('and Undo takes back the version alone', wait(lambda: r.state()['tracks'] == later, 10), r.s.run(TITLES))
    r.check('no error toast', not r.errors(), r.errors())



@flow('ai_team_go_with', 'The user goes with one of three agents before they are done: the others stop, and its version goes into the '
      'project by itself once it is done, which one Undo takes back with the cut', before=setup)
def ai_team_go_with(r):
    open_panel(r)
    before = r.state()['tracks']
    choose(r, 3, 'Different looks')
    r.key('Escape')
    send(r, 'Make it nice')
    wait(lambda: r.s.run(TEAM), 30)
    r.s.run("document.querySelectorAll('[data-team-tabs] [role=tab]')[2].click()")
    r.check('the third agent\'s work is on the timeline', wait(lambda: r.s.run(TITLES) == ['Brick wall'], 15), r.s.run(TITLES))
    click(r, 'Go with Brick wall', ACTIONS)
    r.check('the others stop and it goes on', wait(lambda: [m['state'] for m in r.s.run(TEAM)['members']] in (['stopped', 'stopped', 'working'], ['done', 'stopped', 'working']), 10), r.s.run(TEAM))
    r.shot('going')
    wait(lambda: idle(r), 30)
    r.check('its version goes into the project by itself', wait(lambda: (l := r.s.run(LOOKS)) and l['used'] and r.s.run(OWN) == ['Brick wall'], 15), [r.s.run(LOOKS), r.s.run(OWN)])
    r.check('the editor shows the project, which takes edits again', wait(lambda: r.s.run("const s = window.__nuzky.store.getState(); return s.own === null && s.aiRun === null"), 5))
    r.check('the others are kept too', len(r.s.run(LOOKS)['names']) == 3, r.s.run(LOOKS))
    r.shot('in')
    r.s.run('document.activeElement?.blur()')
    r.key('z', ctrlKey=True)
    r.check('one Undo takes back the version and the cut', wait(lambda: r.state()['tracks'] == before, 10), r.s.run(TITLES))
    choose(r, 2, 'Different looks')
    r.key('Escape')
    send(r, 'This will take long')
    wait(lambda: r.s.run(TITLES) == ['Spotlight'], 30)
    r.s.run("document.activeElement?.blur(); window.__nuzky.store.getState().edit({type: 'renameProject', name: 'x'})")
    wait(lambda: r.s.run("const b = [...document.querySelectorAll('button')].find((b) => b.textContent.trim() === 'Stop and edit'); b?.click(); return !!b"), 5)
    wait(lambda: idle(r), 15)
    time.sleep(1)
    r.s.run("window.__nuzky.store.getState().edit({type: 'renameProject', name: 'mine'})")
    r.check('Stop and edit gives back the project itself, which takes edits, and keeps the versions', wait(lambda: r.s.run("const s = window.__nuzky.store.getState(); return s.own === null && s.snap.project.name") == 'mine', 5)
            and r.s.run(TITLES) == [] and len(r.s.run(LOOKS)['names']) == 2, [r.s.run(TITLES), r.s.run(LOOKS)])
    r.check('nothing of the agents is left on the computer', wait(lambda: left(r) == [], 15), left(r))
    r.check('no error toast', not r.errors(), r.errors())

@flow('ai_team_split', 'Four agents share one video: their parts come together in the project, the first agent looks it over, one Undo '
      'takes all back; stopping one or all keeps what they did, and another project leaves nothing running', before=setup)
def ai_team_split(r):
    open_panel(r)
    before = r.state()['tracks']
    choose(r, 4, 'Split the work')
    r.key('Escape')
    send(r, 'Make it nice')
    wait(lambda: r.s.run(TEAM), 30)
    r.shot('working')
    wait(lambda: idle(r), 90)
    r.check('each part has its title and they share one track', r.s.run(TITLES) == ['Part 1', 'Part 2', 'Part 3', 'Part 4']
            and sum(t['kind'] == 'text' for t in r.state()['tracks']) == 1, [r.s.run(TITLES), [(t['kind'], len(t['clips'])) for t in r.state()['tracks']]])
    r.check('the first agent looked it over and closed the message', 'Video má 4 titulky' in panel(r)['text'] and runs(r)[-1]['session'] == runs(r)[0]['session'], panel(r)['text'])
    r.shot('together')
    r.s.run('document.activeElement?.blur()')
    r.key('z', ctrlKey=True)
    r.check('one Undo takes back everything the agents did', wait(lambda: r.state()['tracks'] == before, 10), r.s.run(TITLES))

    choose(r, 3, 'Split the work')
    r.key('Escape')
    already = len(list((r.work / 'fake').glob('titled-*')))
    send(r, 'This will take long')
    wait(lambda: (t := r.s.run(TEAM)) and not t['ended'] and all(len(m['items']) for m in t['members']), 30)
    wait(lambda: len(r.s.run(TEAM)['members']) == 3 and all('steps' in m['items'] for m in r.s.run(TEAM)['members']), 20)
    titled(r, already + 3)
    r.s.run("document.querySelector('aside[aria-label=AI] button[aria-label^=\"Stop Part 1\"]').click()")
    r.check('one agent stops and the others go on', wait(lambda: [m['state'] in ('working', 'waiting') for m in r.s.run(TEAM)['members']] == [False, True, True], 10), r.s.run(TEAM))
    r.shot('one-stopped')
    click(r, 'Stop all')
    r.check('Stop all ends them, keeps what they did and unlocks the project', wait(lambda: idle(r) and r.s.run('return window.__nuzky.store.getState().aiRun') is None, 10)
            and r.s.run(TITLES) == ['Part 1', 'Part 2', 'Part 3'], [agent(r), r.s.run(TITLES)])
    r.check('nothing of them is left', wait(lambda: left(r) == [], 15), left(r))
    r.shot('stopped')

    kept = r.state()['tracks']
    choose(r, 3, 'Split the work')
    r.key('Escape')
    already = len(list((r.work / 'fake').glob('titled-*')))
    send(r, 'This will take long')
    wait(lambda: (t := r.s.run(TEAM)) and not t['ended'] and len(t['members']) == 3 and all('steps' in m['items'] for m in t['members']), 40)
    titled(r, already + 3)
    # What "Undo changes and open" asks for before it opens the other project.
    r.s.run("const s = window.__nuzky.store.getState(); window.__nuzky.api.stopRun(s.snap.sessionEpoch, true).then((snap) => s.setSnap(snap))")
    r.check('undoing the changes before another project opens takes back all the message did', wait(lambda: idle(r) and r.state()['tracks'] == kept, 10),
            [agent(r), r.s.run(TITLES)])
    r.check('and leaves nothing of the agents', wait(lambda: left(r) == [], 15), left(r))
    choose(r, 2, 'Split the work')
    r.key('Escape')
    send(r, 'Make it nice and end slowly')
    r.check('the first agent finishes the parts that came together', wait(lambda: 'Last' in r.s.run(TITLES), 60) and 'Part 1' in r.s.run(TITLES), [r.s.run(TITLES), panel(r)['text'][-400:]])
    r.s.run("const s = window.__nuzky.store.getState(); window.__nuzky.api.stopRun(s.snap.sessionEpoch, true).then((snap) => s.setSnap(snap))")
    r.check('undoing the changes then takes back the parts too', wait(lambda: idle(r) and r.state()['tracks'] == kept, 10), [agent(r), r.s.run(TITLES)])

    choose(r, 5, 'Different looks')
    r.key('Escape')
    already = len(list((r.work / 'fake').glob('titled-*')))
    send(r, 'This will take long')
    wait(lambda: (t := r.s.run(TEAM)) and len(t['members']) == 5 and not t['ended'], 30)
    titled(r, already + 5)
    r.shot('five')
    if resize(r, 1024, 640):
        r.shot('five-small')
        resize(r, *WINDOW)
    r.s.run("window.__nuzky.api.newProject ? window.__nuzky.api.newProject(1080, 1920).then((s) => window.__nuzky.store.getState().setSnap(s)) : null")
    r.check('opening another project ends all five and removes their copies', wait(lambda: left(r) == [], 20), left(r))
    r.check('no error toast', not r.errors(), r.errors())
