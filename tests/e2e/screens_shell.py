import time

from e2e.harness import Bridge, flow, wait
from e2e.screens import EDITOR, SIZES, ai_open, close_all, resize, set_ai, setup, step

ST = 'window.__nuzky.store.getState()'
TAB = "document.querySelector('[role=tablist][aria-label=Library] [data-tab=\"' + arguments[0] + '\"]')"
PANE = "return !!document.querySelector('[data-library-pane]')"


def click_tab(r, tab):
    r.s.run(f'{TAB}.click()', tab)
    time.sleep(0.5)


def shared(r):
    return bool(r.s.run("return !!document.querySelector('[role=tablist][aria-label=Column]')"))


@flow('screens-shell', 'The editor shell at 1440 x 900, 1512 x 945 and 1024 x 640: the library rail beside the library, the library '
      'folded into the rail while the AI is docked and opened beside the preview, the column the AI shares with the inspector, '
      'toasts, the cover editor beside a docked AI and the AI lock, for looking at the design', before=setup)
def screens_shell(r):
    wait(lambda: r.s.run(EDITOR), 20)
    r.s.run("window.__nuzky.store.getState().edit({type: 'addText', startUs: 1000000, text: 'AIRTIME', style: {fontSize: 120, color: '#ffffff'}})")
    time.sleep(1)
    main = r.track('main')
    r.check('the AI panel docks at the right by default', r.s.run('return window.__nuzky.dock.getState().mode') == 'right')
    for width, height in SIZES:
        tag = f'{width}x{height}'
        resize(r, width, height)
        set_ai(r, False)
        close_all(r)
        r.s.run(f'{ST}.select([]); {ST}.seek(1500000)')
        step(r, f'{tag}-rail-media', lambda: click_tab(r, 'media'))
        labels = r.s.run("""return [...document.querySelectorAll('[role=tablist][aria-label=Library] [role=tab]')]
                            .map((t) => { const s = t.querySelector('span').getBoundingClientRect(), b = t.getBoundingClientRect();
                                          return [t.dataset.tab, s.left >= b.left && s.right <= b.right, t.offsetHeight]; })""")
        r.check(f'{tag}: ten rail items, every label whole', len(labels) == 10 and all(ok for _, ok, _ in labels), labels)
        step(r, f'{tag}-rail-tools', lambda: click_tab(r, 'tools'))

        def keyboard():
            r.s.run(f"{TAB}.focus()", 'tools')
            r.key('ArrowUp')
            time.sleep(0.5)
        step(r, f'{tag}-rail-keyboard', keyboard)
        r.check(f'{tag}: ↑ on the rail moves to Plugins and shows it', r.s.run(f'return {ST}.panelTab') == 'plugins'
                and r.s.run('return document.activeElement?.dataset.tab') == 'plugins')
        click_tab(r, 'media')
        # Opened right after working in the library, the library would stay open.
        r.s.run('document.activeElement?.blur()')
        time.sleep(2.2)

        step(r, f'{tag}-ai', lambda: set_ai(r, True))
        folded = r.s.run('return !!document.querySelector("[role=tablist][aria-label=Library][data-folded]")')
        r.check(f'{tag}: the library folds into its rail beside the AI', folded and not r.s.run(PANE))
        r.check(f'{tag}: the AI shares the inspector column only where a column does not fit', shared(r) == (width < 1030))
        step(r, f'{tag}-ai-media', lambda: click_tab(r, 'media'))
        beside = r.s.run("""const box = (q) => document.querySelector(q)?.getBoundingClientRect();
            const [library, preview, inspector] = ['[data-library-pane]', 'section[aria-label=Preview]', 'aside[aria-label=Inspector], aside[aria-label=AI]'].map(box);
            return library && [library.right <= preview.left, preview.right <= inspector.left, preview.width >= 340, document.documentElement.scrollWidth <= innerWidth];""")
        r.check(f'{tag}: a rail item opens the library beside the preview, which keeps its least width', beside == [True] * 4, beside)
        step(r, f'{tag}-ai-tools', lambda: click_tab(r, 'tools'))
        click_tab(r, 'tools')
        r.check(f'{tag}: choosing the open item again closes it', not r.s.run(PANE))
        click_tab(r, 'audio')
        r.s.run("document.querySelector('[data-library-pane] input, [data-library-pane] button')?.focus()")
        r.key('Escape')
        time.sleep(0.4)
        r.check(f'{tag}: Esc closes it and gives the rail item the keyboard',
                not r.s.run(PANE) and r.s.run('return document.activeElement?.dataset.tab') == 'audio')

        step(r, f'{tag}-ai-selected', lambda: (r.s.run(f'{ST}.select([arguments[0]])', main[0]['id']), time.sleep(0.6)))
        if shared(r):
            r.check(f'{tag}: the Inspector tab has a dot while something is selected',
                    r.s.run("return document.querySelector('[role=tablist][aria-label=Column] [data-tab=inspector]').getAttribute('aria-label')") == 'Inspector, something is selected')
            step(r, f'{tag}-shared-inspector', lambda: (r.s.run("document.querySelector('[role=tablist][aria-label=Column] [data-tab=inspector]').click()"), time.sleep(0.6)))
            r.check(f'{tag}: the switch shows the inspector', r.s.run("return !!document.querySelector('aside[aria-label=Inspector]')"))
            r.key('j', ctrlKey=True)
            time.sleep(0.5)
            r.check(f'{tag}: Ctrl+J there shows the conversation again', ai_open(r) and r.s.run('return window.__nuzky.dock.getState().column') == 'ai')
            r.s.run("document.querySelector('[role=tablist][aria-label=Column] [data-tab=ai]').focus()")
            r.key('ArrowRight')
            time.sleep(0.4)
            r.check(f'{tag}: → on the switch shows the inspector and keeps the keyboard on the switch',
                    r.s.run('return window.__nuzky.dock.getState().column') == 'inspector' and r.s.run('return document.activeElement?.dataset.tab') == 'inspector')
            r.key('ArrowLeft')
            time.sleep(0.4)
            r.check(f'{tag}: ← goes back to the conversation', ai_open(r) and r.s.run('return document.activeElement?.dataset.tab') == 'ai')
        r.s.run(f'{ST}.select([])')

        r.s.run(f"{ST}.toast({{kind: 'info', text: 'Imported 3 videos'}})")
        step(r, f'{tag}-ai-toast', lambda: time.sleep(0.6))
        r.s.run(f'{ST}.dismissToast({ST}.toasts.at(-1).id)')

        click_tab(r, 'media')
        bridge = Bridge(r, r.s.run(f'return {ST}.snap.path'))
        try:
            run = bridge.call('begin_run', {'label': 'Tighten the opener'})
            wait(lambda: r.s.run(f'return {ST}.lockShown'), 10)
            step(r, f'{tag}-ai-locked', lambda: time.sleep(0.8))
            bridge.call('end_run', {'run_id': run['run_id'], 'action': 'keep'})
            wait(lambda: not r.s.run(f'return {ST}.aiRun'), 10)
        finally:
            bridge.close()
        r.s.run("window.__nuzky.store.setState({libraryOpen: false})")

        step(r, f'{tag}-ai-cover', lambda: (r.s.run("window.__nuzky.cover.setState({open: 'cover_9x16'})"), time.sleep(0.8)))
        r.check(f'{tag}: the cover frames keep the library place beside a docked AI', r.s.run("""const a = document.querySelector('aside[aria-label="Cover frames"]')?.getBoundingClientRect();
            const p = document.querySelector('section[aria-label=Preview]')?.getBoundingClientRect();
            return !!a && !!p && p.width >= 330 && p.left >= a.right""") is True)
        r.s.run("window.__nuzky.cover.setState({open: null})")
        set_ai(r, False)
        time.sleep(0.4)

    # Wide enough for the AI's column until the library opens: the panel moves, and the keyboard is not its.
    resize(r, 1280, 800)
    set_ai(r, True)
    r.s.run("window.__nuzky.store.setState({libraryOpen: false})")
    time.sleep(0.4)
    r.check('1280x800: the AI has a column of its own', not shared(r))
    focused = lambda: r.s.run('return document.activeElement?.dataset.tab ?? document.activeElement?.tagName')
    r.s.run(f"{TAB}.focus(); {TAB}.dispatchEvent(new MouseEvent('click', {{bubbles: true, detail: 1}}))", 'media')
    r.check('1280x800: the library moves the AI to the inspector column and leaves the keyboard alone',
            wait(lambda: shared(r) and r.s.run(PANE), 5) and focused() == 'media', focused())
    r.key('Escape')
    r.check('1280x800: Esc brings the column back with the keyboard on the rail item',
            wait(lambda: not shared(r) and not r.s.run(PANE), 5) and focused() == 'media', focused())
    r.s.run(f"{TAB}.focus(); {TAB}.dispatchEvent(new MouseEvent('click', {{bubbles: true, detail: 1}}))", 'media')
    wait(lambda: shared(r), 5)
    r.s.run("window.__nuzky.dock.setState({column: 'inspector'})")
    time.sleep(0.4)
    r.key('Escape')
    r.check('1280x800: so it does when the column showed the inspector', wait(lambda: not shared(r) and ai_open(r), 5) and focused() == 'media', focused())
    set_ai(r, False)
    click_tab(r, 'media')
    # Long enough that the library closes as the AI opens.
    time.sleep(2.2)
    set_ai(r, True)
    r.check('1280x800: opened again, the AI panel takes the keyboard', wait(lambda: focused() == 'TEXTAREA', 3), focused())
