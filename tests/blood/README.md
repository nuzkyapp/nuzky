# Journeys through the whole Blood app

`tests/e2e` drives the Rust app. Here its Blood counterpart: `blood/ui` and `blood/ui_flows` follow the screens over a stand-in backend, and the journeys in this folder go through the built app, its real engine and real media.

```sh
bash scripts/fixtures.sh                                   # once: media and models
scripts/blood-app.sh nz.nuzky_dev <folder>/Nuzky.app       # the runner builds nothing
python3 tests/blood/run.py <folder>/Nuzky.app              # all, three side by side
python3 tests/blood/run.py <folder>/Nuzky.app crop masks   # some
python3 tests/blood/run.py --list
```

Python needs Pillow and numpy, and FFmpeg has to be on `PATH`. A run opens no window, plays nothing and reaches no server outside this computer. Every journey has a home, data and time limit of its own; those that measure time run last and alone. `smooth_playback` needs a computer that is not busy with anything else: when frames are missing, its line says how busy it was. One that fails leaves a folder named in its line: `journey.txt`, `failed.png` with the window and `failed.txt` with its words.

- `app.py` starts the app and speaks to `blood/shell/drive.blood`.
- `rig.py` has `Person` (what somebody does and sees), `Agent` (an agent of their own over `nuzky mcp`), pictures and sound compared, and servers in the place of the network.
- A journey is a function with `@journey("what it proves")` in one of the files `run.py` lists. It presses what a person presses where that is what it proves, and otherwise asks the app with `req`, as its panels do.

## Where each flow of tests/e2e is covered

`name` is a journey, "words" a test of the named file in `blood/ui` (`ai` is `ai_tests.blood`) or of the named package. **waits**: a part of the flow goes through a screen that is on a branch of its own; the last column says what is to be followed here once it is merged. Of 119 flows 84 are covered, 34 wait and 1 is covered in part. A flow counts as covered when what it is about is followed; looks and wording are not repeated.

| Flow | Covered | By | Missing |
| --- | --- | --- | --- |
| account | waits | ui-settings: "account: sign in with Cancel, sync, …"; the server's side in nz.app sync_account_tests | signing in through the real account server and a restart, once Settings › Account is here |
| account-sync | waits | ui-settings; home "account_sync: History shows …"; nz.app sync_tests | two computers over the real account server, from Settings › Account |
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
| chatgpt | waits | ui-settings: "chatgpt: continue, Cancel, the plan, …" | tokens kept private and renewed after a restart, from Settings › AI |
| clipboard | yes | timeline "clipboard"; ui_flows "clipboard keys leave the clips alone in the transcript"; `paste_later` | |
| close-window | yes | home "close-window"; `first_run`, `save_fails` | |
| colour-fields | yes | inspector_looks "colour-fields"; `colour_fields` | |
| connect | waits | ui-settings: "connect: three agents, …"; `connect_agents` writes the real files | the same from Settings › AI |
| corrections | yes | ui_flows "corrections"; `corrections` | |
| crop | yes | preview "a picture is cropped …", "playing keeps the crop …"; `crop` | |
| cutout | yes | inspector_looks "cutout"; preview "the brush marks an object …"; `cut_out` | |
| diagnostics | waits | ui-export: "diagnostics: Report a bug …"; `killed` | a report saved by the real app |
| edit | yes | timeline "edit"; `first_run`, `sound_settings` | |
| enhance | waits | inspector_looks "enhance"; ui-export: "enhance: the model is asked for first …"; `enhance` | the question before the download and Compare one frame in the real app |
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
| go_back | waits | ui-export: "go_back …"; nz.shell "going back takes only the version asked for" | the menu that offers it |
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
| keys | waits | flows "keys"; frame "the editor's keys …"; ui-settings: "keys: record a key, …" | keys changed in Settings › Keyboard that outlast a restart |
| launcher | yes | home "launcher"; `projects` | |
| long_project | yes | timeline "long_project"; `long_project` (says its times) | |
| main_speed | yes | inspector "a speed typed for a take …" | |
| masks | yes | inspector "masks are added …"; preview "masks are moved …"; `masks` | |
| overlay-lane | yes | timeline "overlay-lane" | |
| own-voice | partly | voiceover "own-voice"; `own_voice` refuses another text and keeps nothing | a voice made by the real models: they are several GB and scripts/fixtures.sh does not have them |
| person-question | waits | ai "Other screens hand work to the AI …"; ui-export: "speech_model, person-question …"; `on_stage` | the question's dialog in the real app |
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
| screens | waits | preview "in the smallest window …", "L and J play …" | pictures of Export and Settings |
| screens-home-palette | waits | home "screens-home-palette" | pictures of Settings › Account and the update's card |
| screens-inspector | yes | inspector_looks "screens-inspector"; inspector "the inspector shows the project …" | |
| screens-shell | yes | home "screens-topbar-export and screens-shell"; panel "The rail goes with the keyboard …"; ai "The panel moves …" | |
| screens-timeline | yes | timeline "screens-timeline" | |
| screens-tools | yes | panel "Tools: …", both | |
| screens-topbar-export | yes | home "screens-topbar-export and screens-shell"; export "screens-topbar-export …"; `export_by_hand` | |
| settings | waits | ui-settings: "settings: panes by click …" | caches cleared under an open project |
| setup_captions | waits | ui-settings: "setup: the captions model …" | a real download stopped, gone on with and kept over a restart |
| share | yes | home "share", both; nz.shell "a phone with the code …"; `phone`, `phone_ai` | |
| smooth_playback | yes | preview "a playing frame shows once …"; `smooth_playback` | |
| sound-effects | yes | inspector "a voice, an equalizer or a room …"; `sound_settings` | |
| sounds | yes | sounds "sounds: …", all three; `sound_library`, `sound_effects` | |
| speech_card | waits | nz.analysis goes on on the processor; ui-settings: "models: … the graphics card" | not on a Mac: Metal is not known to end the app, so neither app leaves it there |
| speech_model | waits | ui-export: "speech_model, person-question …"; `model_questions` | the question's dialog in the real app |
| split-sound | yes | inspector "splitting voice and background …"; timeline "split-sound"; `split_sound` | |
| style | waits | ui-style: ui_flows "style"; `style`, `learn_style` | Accept all and what the agent then reads, from the page |
| style_update | waits | ui-style: ui_flows "style_update" | the rewrite by the person's AI in the real app |
| switch_work | yes | home "switch_work"; preview "opening another project …"; `switch_work` | |
| telemetry | waits | ui-export and ui-settings: "telemetry: …"; nz.app telemetry_tests; `quits` sends nothing unasked | the question and what it then sends |
| templates | waits | panel "Templates: …"; ui-style: "templates: …"; `templates` | the page of templates in the real app |
| terminal_command | waits | ui-settings: "terminal command …" | the real links in the folders of the terminal |
| text-style | yes | inspector_looks "text-style"; `text_look` | |
| thumbnail | yes | cover, both; export "thumbnail …"; `cover_by_hand`, `cover` | |
| timeline_move | yes | timeline "timeline_move" | |
| timeline_move_main | yes | timeline "timeline_move_main" | |
| timeline_select | yes | timeline "timeline_select" | |
| timelines | yes | timeline "timelines"; export "timelines …"; `timelines_by_hand`, `retry_timelines`, `after_a_restart`, `exports` | |
| toolbar | yes | timeline "toolbar"; flows "toolbar" | |
| tools | yes | panel "Tools: …", both | |
| tour | waits | ai "The tour's demo …"; ui-export: "tour …"; `sample` | the card that leads through it in the real app |
| track-lock | yes | timeline "track-lock"; `locked_track` | |
| transcript-cuts | yes | ui_flows "transcript-cuts" | |
| transcript-range | yes | ui_flows "transcript-range" | |
| transcript-reopen | yes | ui_flows "transcript-reopen"; `corrections` | |
| transitions | yes | timeline "transitions"; panel "Transitions: …", both | |
| update_over_video_map | waits | ui-export: "updates: the update does not wait …" | the update that ends that work |
| updates | waits | ui-export: "updates: …"; nz.shell updates_flow_tests | the daily check and the card in the real app |
| voiceover | yes | voiceover "voiceover"; `voiceover` | |
| youtube | yes | sounds "youtube: …" and "Video from YouTube …"; `youtube` | |
| zoom-job | yes | transcript_panel "zoom-job"; `transcript` | |
