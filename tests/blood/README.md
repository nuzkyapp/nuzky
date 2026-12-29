# Journeys through the whole Blood app

`tests/e2e` drives the Rust app. Here its Blood counterpart: `blood/ui` and `blood/ui_flows` follow the screens over a stand-in backend, and the journeys in this folder go through the built app, its real engine and real media.

```sh
bash scripts/fixtures.sh                                   # once: media and models
scripts/blood-app.sh nz.nuzky_dev <folder>/Nuzky.app       # the runner builds nothing
python3 tests/blood/run.py <folder>/Nuzky.app              # all, three side by side
python3 tests/blood/run.py <folder>/Nuzky.app crop masks   # some
python3 tests/blood/run.py --list
```

Python needs Pillow and numpy, and FFmpeg has to be on `PATH`. The journeys of `accounts.py` that sign in need the account server built once, `npm ci && npm run build` in `account/`, and Node. A run opens no window, plays nothing and reaches no server outside this computer. Every journey has a home, data and time limit of its own; those that measure time run last and alone. `smooth_playback` needs a computer that is not busy with anything else: when frames are missing, its line says how busy it was. One that fails leaves a folder named in its line: `journey.txt`, `failed.png` with the window and `failed.txt` with its words.

- `app.py` starts the app and speaks to `blood/shell/drive.blood`.
- `rig.py` has `Person` (what somebody does and sees), `Agent` (an agent of their own over `nuzky mcp`), pictures and sound compared, and servers in the place of the network.
- `speed.py` prints how fast the app is: the turns of its window while somebody scrubs, plays, drags, types and scrolls in ten minutes of 300 pieces, its start, an export, its memory. It judges nothing. Build with `--release` first; its own text says how to read the numbers.
- `window.m` runs the app's own native code for windows and the menu bar over Blood's window code, in windows nobody sees; the journey `window` builds it with `clang`. `bugs.py` has the app meet bugs of its own.
- A journey is a function with `@journey("what it proves")` in one of the files `run.py` lists. It presses what a person presses where that is what it proves, and otherwise asks the app with `req`, as its panels do.

## Where each flow of tests/e2e is covered

`name` is a journey, "words" a test of the named file in `blood/ui` (`ai` is `ai_tests.blood`) or of the named package. Of 119 flows 115 are covered and 4 in part; the last column says what is missing. A flow counts as covered when what it is about is followed; looks and wording are not repeated.

| Flow | Covered | By | Missing |
| --- | --- | --- | --- |
| account | yes | ui-settings: "account: sign in with Cancel, sync, …"; the server's side in nz.app sync_account_tests; `account` | |
| account-sync | yes | ui-settings; home "account_sync: History shows …"; nz.app sync_tests; `two_computers` | |
| ai_attachments | yes | ai "Pictures and videos go with a message …"; `panel_paste` | |
| ai_panel | yes | ai "The panel opens as a column …", "A message sent while the agent works …"; `panel_cut`, `panel_steer`, `panel_stop` | |
| ai_panel_chatgpt | yes | ai "ChatGPT on the plan …"; `panel_chatgpt` | |
| ai_panel_chats | yes | ai "Past chats list newest first …"; `panel_chats` | |
| ai_panel_codex | yes | ai "Codex: …"; `panel_codex` | |
| ai_panel_jobs | yes | ai "A job outlasts the turn …"; `panel_job` | |
| ai_panel_taken_back | yes | ai "A run the agent takes back itself …"; `panel_taken_back` | |
| ai_team_crash | yes | `panel_crash` | |
| ai_team_looks | yes | ai "Three agents make three versions …"; panel "Versions of the agents …"; `panel_team` | |
| ai_team_split | yes | ai "Agents that split the work …"; `panel_split` | |
| awake | yes | `awake` | |
| background | yes | inspector_looks "background"; `background` | |
| beat-cuts | yes | timeline "beat-cuts"; inspector "the beat of a song …"; `beats` | |
| bilingual | yes | inspector_looks "bilingual"; panel "Captions: the languages …"; `translated_captions` | |
| capcut-open | yes | home "capcut-open"; `capcut_draft` | |
| caption-text | yes | inspector_looks "caption-text"; preview "a caption dragged …"; `text_look` | |
| captions | yes | panel "Captions: …"; `captions` | |
| chatgpt | yes | ui-settings: "chatgpt: continue, Cancel, the plan, …"; `chatgpt` | |
| clipboard | yes | timeline "clipboard"; ui_flows "clipboard keys leave the clips alone in the transcript"; `paste_later` | |
| close-window | yes | home "close-window"; `first_run`, `save_fails` | |
| colour-fields | yes | inspector_looks "colour-fields"; `colour_fields` | |
| connect | yes | ui-settings: "connect: three agents, …"; `connect_agents`, `outside_agents`, `agent_access` | |
| corrections | yes | ui_flows "corrections"; `corrections` | |
| crop | yes | preview "a picture is cropped …", "playing keeps the crop …"; `crop` | |
| cutout | yes | inspector_looks "cutout"; preview "the brush marks an object …"; `cut_out` | |
| diagnostics | yes | ui-export: "diagnostics: Report a bug …"; nz.app diagnostics_tests; `report`, `killed`, `cannot_write` | the Reload of a window that stopped drawing: the Blood app has no such state, a bug there ends it like any other crash |
| edit | yes | timeline "edit"; `first_run`, `sound_settings` | |
| enhance | yes | inspector_looks "enhance"; updates "enhance: the model is asked for first …"; nz.engine.qa "an export of a part waits only …"; `enhance`, `compare_enhanced` | |
| export | yes | export "export: a file in the way …"; `export_by_hand`, `exports`, `cannot_write`, `quit_while_exporting`, `like_the_preview` | |
| export_formats | yes | export "export_formats …"; `formats_by_hand`, `hdr_by_hand`, `see_through`, `other_formats` | |
| export_part | yes | export "export_part …"; `part_by_hand`, `other_formats` | |
| export_retry | yes | export "export_retry …"; `retry_by_hand`, `retry_timelines`, `cut_by_hand`, `cover_by_hand` | |
| export_srt | yes | export "export_srt …"; `captions_by_hand`, `captions`; `chapters_by_hand` for the chapters beside it | |
| file_dialog | partly | `file_dialog`: the app's own native code in a window outside of every display | the same from Change… in the real app and its toast: an app that is tested has no window, so its dialogs answer by themselves |
| first-reel | yes | `first_reel` | |
| first-run | yes | home "first-run"; `first_run`, `top_bar` | |
| flip | yes | inspector "Flip horizontally …"; timeline "flip"; `agent_at_work`, `like_the_preview` | |
| gallery-looks | yes | inspector_looks and plugins "gallery-looks"; `gallery_looks` | |
| go_back | yes | updates "go_back …"; nz.shell "going back takes only the version asked for"; `go_back` | |
| graphics | yes | inspector_looks "graphics"; `motion_graphic` | |
| graphics-3d | yes | inspector_looks "graphics-3d"; `scene_3d` | |
| graphics-3d-person | yes | inspector_looks "graphics-3d-person"; `on_stage` | |
| graphics_fallback | yes | `graphics_fallback` | |
| hdr | yes | `hdr` | |
| heic | yes | `heic_photo` | |
| history | yes | home "history"; `top_bar`, `agent_at_work`, `after_a_restart` | |
| home | yes | home "home: …"; `projects` | |
| insert | yes | timeline "insert"; panel "Media dragged to the timeline …" | |
| karaoke | yes | inspector_looks "karaoke"; `karaoke` | |
| keyframe-curve | yes | inspector "the move between two keyframes …" | |
| keys | yes | flows "keys"; frame "the editor's keys …"; settings "keys: record a key, …"; updates "keys: the question …"; `own_keys` | |
| launcher | yes | home "launcher"; `projects` | |
| long_project | yes | timeline "long_project"; `long_project` (says its times) | |
| main_speed | yes | inspector "a speed typed for a take …" | |
| masks | yes | inspector "masks are added …"; preview "masks are moved …"; `masks` | |
| overlay-lane | yes | timeline "overlay-lane" | |
| own-voice | partly | voiceover "own-voice"; `own_voice` refuses another text and keeps nothing | a voice made by the real models: they are several GB and scripts/fixtures.sh does not have them |
| person-question | yes | ai "Other screens hand work to the AI …"; updates "speech_model, person-question …"; `on_stage`, `models_for_a_person` | |
| pip | yes | inspector_looks "pip"; preview "a picture dragged over the frame …"; `like_the_preview` | |
| playhead | yes | timeline "playhead" | |
| plugin_autorun | yes | plugins and inspector_looks "plugin_autorun"; export "plugin_autorun …"; `plugins_before_export`, `runs_after_import` | |
| plugin_full_access | yes | plugins and inspector_looks "plugin_full_access"; `full_access` | |
| plugin_panel | yes | plugins and inspector_looks "plugin_panel" | |
| plugins | yes | plugins and inspector_looks "plugins"; `plugins`, `stop_and_launch` | |
| plugins_gallery | yes | plugins and inspector_looks "plugins_gallery"; nz.mcp plugin_gallery_tests; `plugins` | |
| preview | yes | preview "mute silences …"; `preview_only` | |
| preview_speed | yes | preview "L and J play …"; `preview_only` | |
| preview_window | yes | preview "the preview goes in a window …"; `preview_window` | |
| project-format | yes | home "project-format"; `newer_project`, `old_and_damaged` | |
| proxy | yes | `preview_copies` | |
| quality | yes | home "quality"; `quality_chosen`, `top_bar` | |
| read-aloud | yes | voiceover "read-aloud"; inspector "a clip read aloud …"; `read_aloud` | |
| reels | yes | reels, all three; `make_reel` | |
| reframe | yes | preview "Reframe is reached by keyboard …"; `reframe`; `model_questions` has an agent do it | |
| relink | yes | panel "Media: a missing file …"; timeline "relink"; `relink` | |
| screen_recording | yes | panel "Media: Record screen …"; `record_screen`, `record_pointer` | |
| screens | yes | preview "in the smallest window …", "L and J play …"; `every_size` | pictures to look at the design by: the journey checks that dialogs fit, not how they look |
| screens-home-palette | partly | home "screens-home-palette"; `every_size` | the update's card on the projects in the real app; the updates flow has it |
| screens-inspector | yes | inspector_looks "screens-inspector"; inspector "the inspector shows the project …" | |
| screens-shell | yes | home "screens-topbar-export and screens-shell"; panel "The rail goes with the keyboard …"; ai "The panel moves …" | |
| screens-timeline | yes | timeline "screens-timeline" | |
| screens-tools | yes | panel "Tools: …", both | |
| screens-topbar-export | yes | home "screens-topbar-export and screens-shell"; export "screens-topbar-export …"; `export_by_hand` | |
| settings | yes | ui-settings: "settings: panes by click …"; `storage`, `every_size` | |
| setup_captions | yes | settings "setup: the captions model …"; `get_set_up`, `picked_model` | |
| share | yes | home "share", both; nz.shell "a phone with the code …"; `phone`, `phone_ai` | |
| smooth_playback | yes | preview "a playing frame shows once …"; `smooth_playback` | |
| sound-effects | yes | inspector "a voice, an equalizer or a room …"; `sound_settings` | |
| sounds | yes | sounds "sounds: …", all three; `sound_library`, `sound_effects` | |
| speech_card | partly | nz.analysis goes on on the processor; settings "models: … the graphics card" | the crash and the restart in the real app need Linux or Windows: Metal is not known to end the app, so on a Mac neither app leaves the card (`leaves_failed_gpu` in blood/analysis/speech.blood) |
| speech_model | yes | updates "speech_model, person-question …"; `model_questions`, `panel_asks_for_model` | |
| split-sound | yes | inspector "splitting voice and background …"; timeline "split-sound"; `split_sound` | |
| style | yes | ui_flows "style"; `style`, `learn_style`, `style_page` | |
| style_update | yes | ui_flows "style_update"; `old_style` | |
| switch_work | yes | home "switch_work"; preview "opening another project …"; `switch_work` | |
| telemetry | yes | ui-export and ui-settings: "telemetry: …"; style "telemetry: …"; nz.app telemetry_tests; `improve`; `quits` sends nothing unasked | |
| templates | yes | panel "Templates: …"; style "templates: …"; `templates`, `template_page` | |
| terminal_command | yes | ui-settings: "terminal command …"; `terminal` | |
| text-style | yes | inspector_looks "text-style"; `text_look` | |
| thumbnail | yes | cover, both; export "thumbnail …"; `cover_by_hand`, `cover` | |
| timeline_move | yes | timeline "timeline_move" | |
| timeline_move_main | yes | timeline "timeline_move_main" | |
| timeline_select | yes | timeline "timeline_select" | |
| timelines | yes | timeline "timelines"; export "timelines …"; `timelines_by_hand`, `retry_timelines`, `after_a_restart`, `exports` | |
| toolbar | yes | timeline "toolbar"; flows "toolbar" | |
| tools | yes | panel "Tools: …", both | |
| tour | yes | ai "The tour's demo …"; updates "tour: the card leads …"; `sample`, `tour`, `tour_stopped` | |
| track-lock | yes | timeline "track-lock"; `locked_track` | |
| transcript-cuts | yes | ui_flows "transcript-cuts" | |
| transcript-range | yes | ui_flows "transcript-range" | |
| transcript-reopen | yes | ui_flows "transcript-reopen"; `corrections` | |
| transitions | yes | timeline "transitions"; panel "Transitions: …", both | |
| update_over_video_map | yes | updates "updates: the update does not wait …"; `update_over_videos` | |
| updates | yes | updates "updates: …"; nz.shell updates_flow_tests; `daily_check`, `update_refused`, `update_restart` | an installed app that replaces itself and starts again: as in the Rust debug build a folder stands for the installed copy, and the journey starts the next Nuzky; nz.shell "the new app takes the place of the old one in one piece" follows the exchange |
| voiceover | yes | voiceover "voiceover"; `voiceover` | |
| youtube | yes | sounds "youtube: …" and "Video from YouTube …"; `youtube` | |
| zoom-job | yes | transcript_panel "zoom-job"; `transcript` | |
