import type { AgentId } from "./agent";
import { invoke, type Channel } from "@tauri-apps/api/core";
import { SHARED_WORDS, asItIs, sentence, type ErrorWords } from "./errorWords";
import type { GalleryPlugin, GalleryState } from "./gallery";
import type { DubPlan, DubRequest, ElevenLabsAccount, SoundMaker, StorageUsage, StyleSettings, TelemetryStatus } from "./types";
import type { EffectIssue, ListedPlugin, PluginRow, PluginValues } from "./plugins";
import type { ColorLook, LutInfo } from "./color";
import { spoken } from "./languages";
import type { LinkState, NearbyStatus, PhoneCode, SignInOptions, OwnVoiceSetup, OwnVoiceText, CutoutMark, Following, ObjectLook, AccountProvider, AccountStatus, AgentAccess, ImportedKeys, AgentConnection, AgentKind, AgentSetup, AgentStatus, Animation, BeatCutDone, BeatPlans, Boot, BrollChoice, BrollSuggestions, CapCutDraft, CaptionGhost, CaptionPreset, ChapterList, ChatGptStatus, Collection, CoverView, CutLevel, DeletedCollection, SpeechModel, SpeechSetup, OnlineSpeech, EditCmd, EmptyClip, EnhanceLook, Enhancing, ExportModels, ExportFile, ExportRequest, FormatOffer, Filmstrip, FontFamilies, HistoryPeek, LayerBounds, Library, Mono, Part, PausesView, PreviewStarted, PreviewWindowBoot, Project, ProjectPoster, ProjectSummary, ProjectTemplate, ProjectVersion, RecapInfo, ReelCandidate, RecordedClicks, ReelFinish, ReelFraming, Rhythm, Said, ScreenRecording, ScreenWindow, Snapshot, Stem, Sound, SoundImport, SoundKind, SoundPage, SoundSettings, Stabilizing, StickerCatalog, StyleAction, StyleFormEnd, StylePair, StyleView, SyncRevision, SyncStatus, Team, TeamAdded, TeamEntry, TeamFontChoice, TeamItemKind, TeamPeople, TeamReady, TeamRevision, TeamRole, TeamStorage, TeamStyle, TeamStyleAction, OwnStyle, MissingSong, ShareChoices, SharePlan, SongSetup, TeamSuggestion, TeamsView, RevisionView, TemplateInfo, TemplatePictures, TemplatePlan, TemplatePreview, TemplateView, TerminalCommand, TakeChosen, TextStyle, Thumbnail, ThumbnailFormat, TileFrame, TileLook, TileRequest, TimelineExport, TimelineFormat, TimelinePlan, TranscriptCut, TranscriptView, VideoPreview, VisionModels, WordsCorrected, YoutubeVideo, ZoomedOnClicks, ZoomsApplied, NoVoice, VoiceInfo, VoiceoverState } from "./types";
import { KEYCHAIN_HELP, WINDOWS } from "./system";

/**
 * The session a change was made for. Mutating commands carry it, so a change still in flight when
 * another project opens is refused instead of landing in the wrong project.
 */
type Epoch = string | undefined;

/** The team a new project is made for, with the account that is in it; null for a personal one. */
export type InTeam = { account: string; team: string } | null;

export type ExportDestination = { bytes: number; modifiedMs: number | null };

export type FeedbackKind = "idea" | "message";
export type WebPage = "chatGptUsage" | "elevenLabsKeys" | "elevenLabsCredits" | "claudeCodeSetup" | "codexSetup" | "openCodeSetup" | "antigravitySetup" | "supertonicTerms" | "teamTerms" | "repository";

export const api = {
  setUiContext: (selection: string[], playheadUs: number) => invoke<void>("set_ui_context", { selection, playheadUs: Math.round(playheadUs) }),
  resolveRecovery: (action: "keep" | "restore", epoch: Epoch) => invoke<Snapshot>("resolve_recovery", { action, expectedEpoch: epoch }),
  /** Ends the agent's run, keeping its changes as one undo step; `discard` takes them back instead. */
  stopRun: (epoch: Epoch, discard = false) => invoke<Snapshot>("stop_run", { expectedEpoch: epoch, discard }),
  boot: () => invoke<Boot>("boot"),
  applyEdit: (cmd: EditCmd, coalesce: string | null, epoch: Epoch) => invoke<Snapshot>("apply_edit", { cmd, coalesce, expectedEpoch: epoch }),
  /** All or nothing, as one undo step, on the timeline `timelineId` or else the open one. */
  applyEdits: (cmds: EditCmd[], coalesce: string | null, epoch: Epoch, timelineId?: string) => invoke<Snapshot>("apply_edits", { cmds, coalesce, timelineId, expectedEpoch: epoch }),
  /** Shows another timeline of the project from `atUs`, without an undo step. */
  openTimeline: (timelineId: string, atUs: number, epoch: Epoch) => invoke<Snapshot>("open_timeline", { timelineId, atUs: Math.round(atUs), expectedEpoch: epoch }),
  /** Draws the project with `cmds` applied, or as it is for null, without an edit; `id` grows with every call. */
  previewEdits: (id: number, cmds: EditCmd[] | null, epoch: Epoch) => invoke<void>("preview_edits", { id, cmds, expectedEpoch: epoch }),
  /** Tiles' still pictures, drawn by the renderer the export uses; null for one that could not be drawn. */
  tileFrames: (requests: TileRequest[], epoch: Epoch) => invoke<(TileFrame | null)[]>("tile_frames", { requests, expectedEpoch: epoch }),
  /** The pictures a tile plays while pointed at, side by side. */
  tileMotion: (request: TileRequest, epoch: Epoch) => invoke<TileFrame | null>("tile_motion", { request, expectedEpoch: epoch }),
  undo: (epoch: Epoch, steps = 1) => invoke<Snapshot>("undo", { expectedEpoch: epoch, steps }),
  /** The project undo (or redo) would restore and the step's name, without changing anything. */
  peekHistory: (epoch: Epoch, redo: boolean) => invoke<HistoryPeek | null>("peek_history", { expectedEpoch: epoch, redo }),
  redo: (epoch: Epoch) => invoke<Snapshot>("redo", { expectedEpoch: epoch }),
  /** The newest kept versions of the open project, newest first. */
  listVersions: (limit: number) => invoke<ProjectVersion[]>("list_versions", { limit }),
  /** Restores a kept version as one undo step. */
  restoreVersion: (index: number, epoch: Epoch) => invoke<Snapshot>("restore_version", { index, expectedEpoch: epoch }),
  /** The files that wait for their person, and those no person was found in. */
  mattesMissing: () => invoke<[string[], string[]]>("mattes_missing"),
  eyesMissing: () => invoke<string[]>("eyes_missing"),
  /** What enhancing these clips takes and came to, and the files whose copies wait to be made. */
  enhancing: (clipIds: string[], epoch: Epoch) => invoke<Enhancing>("enhancing", { clipIds, expectedEpoch: epoch }),
  /** The picture the clip shows at `atUs` before and after Enhance; `cancelJob("enhance-look:<job>")` stops it. */
  lookAtEnhanced: async (job: string, clipId: string, atUs: number, epoch: Epoch) => {
    const buffer = await invoke<ArrayBuffer>("look_at_enhanced", { job, clipId, atUs, expectedEpoch: epoch });
    const length = new DataView(buffer).getUint32(0, true);
    const look = JSON.parse(new TextDecoder().decode(new Uint8Array(buffer, 4, length))) as EnhanceLook;
    const bytes = look.width * look.height * 4;
    const picture = (at: number) => new ImageData(new Uint8ClampedArray(buffer, 4 + length + at * bytes, bytes), look.width, look.height);
    return { look, before: picture(0), after: picture(1) };
  },
  /** How far following the objects cut out of these clips is and where they need a look. */
  following: (clipIds: string[], epoch: Epoch) => invoke<Following>("following", { clipIds, expectedEpoch: epoch }),
  followObjectAgain: (path: string) => invoke<void>("follow_object_again", { path }),
  /** What `mark` selects in the clip's picture at `tUs`, or what the clip has there without one, with the outline's alpha over the whole upright picture. */
  lookAtObject: async (clipId: string, tUs: number, mark: CutoutMark | null, epoch: Epoch) => {
    const buffer = await invoke<ArrayBuffer>("look_at_object", { clipId, tUs, mark, expectedEpoch: epoch });
    const length = new DataView(buffer).getUint32(0, true);
    const look = JSON.parse(new TextDecoder().decode(new Uint8Array(buffer, 4, length))) as ObjectLook;
    return { look, alpha: new Uint8Array(buffer, 4 + length) };
  },
  stopLookingAtObjects: () => invoke<void>("stop_looking_at_objects"),
  /** What came of stabilizing these clips, and the files whose camera motion waits to be measured. */
  stabilizing: (clipIds: string[], epoch: Epoch) => invoke<Stabilizing>("stabilizing", { clipIds, expectedEpoch: epoch }),
  importMedia: (paths: string[], epoch: Epoch) =>
    invoke<{ snapshot: Snapshot; added: string[]; failed: { path: string; error: string }[]; silent: { path: string; error: string }[] }>("import_media", { paths, expectedEpoch: epoch }),
  /** The media whose file is gone now, by id. */
  missingMedia: (epoch: Epoch) => invoke<string[]>("missing_media", { expectedEpoch: epoch }),
  /** When each of the media was recorded, by id, for `new Date()`; null where nothing says so. */
  mediaDates: (assetIds: string[], epoch: Epoch) => invoke<Record<string, string | number | null>>("media_dates", { assetIds, expectedEpoch: epoch }),
  /** Points missing media at `path`, and the project's other missing media at files of the same names found where it moved too, as one step; `relinked` lists them all. */
  relinkMedia: (assetId: string, path: string, epoch: Epoch) => invoke<{ snapshot: Snapshot; relinked: string[] }>("relink_media", { assetId, path, expectedEpoch: epoch }),
  thumbnail: (assetId: string) => invoke<string | null>("thumbnail", { assetId }),
  /** The asset's thumbnail picture in each look, as PNG data URLs; `null` for a look whose LUT is not in the library. */
  colorPreviews: (assetId: string, looks: ColorLook[]) => invoke<(string | null)[] | null>("color_previews", { assetId, looks }),
  listLuts: () => invoke<LutInfo[]>("list_luts"),
  /** The ids of every LUT clips can play with here, those of teams included. */
  keptLuts: () => invoke<string[]>("kept_luts"),
  /** Copies a .cube file into Nuzky's LUT library; a file Nuzky can't read is refused with why. */
  importLut: (path: string) => invoke<LutInfo>("import_lut", { path }),
  removeLut: (id: string) => invoke<void>("remove_lut", { id }),
  /** Waveform peaks `from..to`; while the sound is still being prepared, only the part decoded so far and `complete: false`. */
  waveform: (assetId: string, stem: Stem | undefined, from: number, to: number) => invoke<{ peaks: number[]; complete: boolean } | null>("waveform", { assetId, stem, from, to }),
  /** The gain Match loudness gives the clip in dB, or null until its file's loudness is measured. */
  matchGain: (clipId: string) => invoke<number | null>("match_gain", { clipId }),
  /** The side of the file's sound that has it all when a microphone recorded on one side only, else null; null until its sound is prepared. */
  soundOnlyIn: (assetId: string) => invoke<Mono | null>("sound_only_in", { assetId }),
  play: () => invoke<void>("play"),
  /** Plays at `rate` times the speed, below zero backwards, on this computer only; the project and the export keep theirs. */
  playAt: (rate: number) => invoke<void>("play_at", { rate }),
  pause: () => invoke<void>("pause"),
  seek: (tUs: number) => invoke<void>("seek", { tUs: Math.round(tUs) }),
  setPreviewBox: (width: number, height: number) => invoke<void>("set_preview_box", { width, height }),
  setPreviewCompare: (split: number | null) => invoke<void>("set_preview_compare", { split }),
  /** The clip the preview shows with its screen while its colour is picked. */
  setPreviewUnkeyed: (clipId: string | null, steady = false, turns: number | null = null) => invoke<void>("set_preview_unkeyed", { clipId, steady, turns }),
  setPreviewMuted: (muted: boolean) => invoke<void>("set_preview_muted", { muted }),
  setPreviewVolume: (volume: number) => invoke<void>("set_preview_volume", { volume }),
  openPreviewWindow: () => invoke<void>("open_preview_window"),
  closePreviewWindow: () => invoke<void>("close_preview_window"),
  previewWindowBoot: () => invoke<PreviewWindowBoot>("preview_window_boot"),
  setPreviewWindowBox: (width: number, height: number) => invoke<void>("set_preview_window_box", { width, height }),
  previewWindowAction: (action: string) => invoke<void>("preview_window_action", { action }),
  listProjects: () => invoke<ProjectSummary[]>("list_projects"),
  terminalCommand: () => invoke<TerminalCommand | null>("terminal_command"),
  /** Whether `nuzky` in a terminal would open the window of an earlier version, from before the command, that took this one's place. */
  terminalCommandOutlives: () => invoke<boolean>("terminal_command_outlives"),
  setTerminalCommand: (on: boolean) => invoke<TerminalCommand | null>("set_terminal_command", { on }),
  agentConnections: () => invoke<AgentConnection[]>("agent_connections"),
  connectAgent: (agent: AgentKind) => invoke<AgentConnection>("connect_agent", { agent }),
  /** Whether the agent is installed, signed in and has Nuzky in its settings. */
  agentStatus: (agent: AgentKind) => invoke<AgentStatus>("agent_status", { agent }),
  /** Rejects with why the agent's own settings do not reach this Nuzky, and what to do. */
  verifyAgent: (agent: AgentKind) => invoke<void>("verify_agent", { agent }),
  /** The `nuzky` server and a first message to paste into an agent Nuzky does not connect itself. */
  agentSetup: (setup: AgentSetup) => invoke<string>("agent_setup", { setup }),
  agentAccess: () => invoke<AgentAccess>("agent_access"),
  setAgentAccess: (on: boolean, atLaunch: boolean) => invoke<AgentAccess>("set_agent_access", { on, atLaunch }),
  /** `renew`: renews the sign-in first when it is about to expire. */
  chatgptStatus: (renew: boolean) => invoke<ChatGptStatus>("chatgpt_status", { renew }),
  /** Opens the browser and answers once it came back, was cancelled or waited 5 minutes. */
  chatgptSignIn: (anotherAccount: boolean) => invoke<ChatGptStatus>("chatgpt_sign_in", { anotherAccount }),
  chatgptCancelSignIn: () => invoke<void>("chatgpt_cancel_sign_in"),
  chatgptSignOut: () => invoke<ChatGptStatus>("chatgpt_sign_out"),
  /** `renew`: renews the sign-in first when it is about to expire. */
  accountStatus: (renew: boolean) => invoke<AccountStatus>("account_status", { renew }),
  /** Opens the browser and answers once it came back, was cancelled or waited 5 minutes. */
  accountSignIn: (provider: AccountProvider, anotherAccount: boolean) => invoke<AccountStatus>("account_sign_in", { provider, anotherAccount }),
  accountCancelSignIn: () => invoke<void>("account_cancel_sign_in"),
  accountSignOut: () => invoke<AccountStatus>("account_sign_out"),
  /** Opens the account's page in the browser. */
  accountManage: () => invoke<void>("account_manage"),
  /** The other ways to sign in the server offers. */
  accountOptions: () => invoke<SignInOptions>("account_options"),
  /** The person's phone and what is copied with it; `nearby-changed` tells each change. */
  nearbyStatus: () => invoke<NearbyStatus>("nearby_status"),
  /** The picture of a project on its way here, as a data URL. */
  nearbyPoster: (id: string) => invoke<string | null>("nearby_poster", { id }),
  nearbyCopy: (on: boolean) => invoke<void>("nearby_copy", { on }),
  /** Takes the open project back from the phone that edits it. */
  nearbyEditHere: () => invoke<void>("nearby_edit_here"),
  /** A code for a phone to sign in with; null when signed out. */
  phoneCode: () => invoke<PhoneCode | null>("phone_code"),
  phoneCodeState: (id: string) => invoke<LinkState>("phone_code_state", { id }),
  /** How syncing Your style and caption styles with the account goes; `sync-changed` tells each change. */
  syncStatus: () => invoke<SyncStatus>("sync_status"),
  /** Syncs in a few seconds. */
  syncNow: () => invoke<void>("sync_now"),
  /** The revisions of Your style (`style`) or My caption styles (`caption-styles`) the account keeps, newest first. */
  syncHistory: (kind: "style" | "caption-styles") => invoke<SyncRevision[]>("sync_history", { kind }),
  syncRevision: (kind: "style" | "caption-styles", revision: number) => invoke<RevisionView>("sync_revision", { kind, revision }),
  /**
   * Makes a revision Your style or My caption styles again, only while they are as the preview saw them (`seen`); it then
   * syncs to the other computers.
   */
  syncRestore: (kind: "style" | "caption-styles", revision: number, seen: string) => invoke<number>("sync_restore", { kind, revision, seen }),
  /** Puts back what restore `number` replaced on this computer, while it is the last restore. */
  syncUndoRestore: (number: number) => invoke<void>("sync_undo_restore", { number }),

  /**
   * The teams of the account signed in and how syncing each goes, without the network; `teams-changed` tells each
   * change, `teams-left` the teams the account is no longer in. `account` below is `TeamsView.account`: a command for
   * another account than the one signed in is refused with ACCOUNT_CHANGED.
   */
  teamsView: () => invoke<TeamsView>("teams_view"),
  teamsSyncNow: () => invoke<void>("teams_sync_now"),
  teamCreate: (account: string, name: string) => invoke<Team>("team_create", { account, name }),
  teamRename: (account: string, team: string, name: string) => invoke<TeamsView>("team_rename", { account, team, name }),
  /** Deletes the team with everything it shares, for everyone. Admins only. */
  teamDelete: (account: string, team: string) => invoke<TeamsView>("team_delete", { account, team }),
  /** LAST_ADMIN when nobody else is an admin. */
  teamLeave: (account: string, team: string) => invoke<TeamsView>("team_leave", { account, team }),
  /** The members and, for admins, the invitations that wait. Needs the internet, as all of the people does. */
  teamPeople: (account: string, team: string) => invoke<TeamPeople>("team_people", { account, team }),
  teamSetRole: (account: string, team: string, member: string, role: TeamRole) => invoke<TeamPeople>("team_set_role", { account, team, member, role }),
  teamRemoveMember: (account: string, team: string, member: string) => invoke<TeamPeople>("team_remove_member", { account, team, member }),
  /** Emails an invitation; the same address again gets a new one. */
  teamInvite: (account: string, team: string, email: string) => invoke<TeamPeople>("team_invite", { account, team, email }),
  teamWithdrawInvite: (account: string, team: string, invite: string) => invoke<TeamPeople>("team_withdraw_invite", { account, team, invite }),
  teamReport: (account: string, team: string, item: string | null, reason: string) => invoke<void>("team_report", { account, team, item, reason }),
  /** What the team shares, of one kind or all, or with `trashed` what is in its trash, the last changed first. */
  teamItems: (account: string, team: string, kind: TeamItemKind | null, trashed: boolean) => invoke<TeamEntry[]>("team_items", { account, team, kind, trashed }),
  /** What takes up the team's storage, by kind. */
  teamStorage: (account: string, team: string) => invoke<TeamStorage>("team_storage", { account, team }),
  /** The small pictures `TeamEntry.thumbnail` and `TeamSuggestion.thumbnail` name, as data URLs in their order. */
  teamThumbnails: (paths: string[]) => invoke<(string | null)[]>("team_thumbnails", { paths }),
  /** Gives an image, a sound, a font or a filter another file; videos that use the old one keep it. */
  teamReplaceFile: (account: string, team: string, item: string, path: string, rights: boolean) => invoke<void>("team_replace_file", { account, team, item, path, rights }),
  /** The names of the person's videos that use an image, a sound or a song of the team, the last changed first. */
  teamItemVideos: (account: string, team: string, item: string) => invoke<string[]>("team_item_videos", { account, team, item }),
  /** The picture of an image, a template or a filter as a data URL; null for other kinds and while the file is not here. */
  teamPicture: (account: string, team: string, item: string) => invoke<string | null>("team_picture", { account, team, item }),
  /** Plays a sound of the team; `sound-preview-ended` names it `team:<item>` and `soundStop` stops it. */
  teamSoundPreview: (account: string, team: string, item: string) => invoke<PreviewStarted>("team_sound_preview", { account, team, item }),
  /** Shares files; `rights` confirms that the person may share sounds and fonts. `teamCancel` stops it. */
  teamAddFiles: (account: string, team: string, kind: TeamItemKind, paths: string[], rights: boolean, role: SoundKind | null = null) => invoke<TeamAdded>("team_add_files", { account, team, kind, paths, rights, role }),
  /** Shares a song by its YouTube link, never its sound. Resolves with the item's id. */
  teamAddSong: (account: string, team: string, link: string, rights: boolean) => invoke<string>("team_add_song", { account, team, link, rights }),
  /** What the person already has that the team may want, without what it has; with null for a team they are about to make. */
  teamSuggestions: (account: string, team: string | null) => invoke<TeamSuggestion[]>("team_suggestions", { account, team }),
  /** Shares things the person has: `image:<path>`, `sound:<Sound.id>`, `font:<family>`, `lut:<id>`, `caption-style:<name>`, `template:<id>`. */
  teamAddOwn: (account: string, team: string, ids: string[], rights: boolean, replace = false) => invoke<TeamAdded>("team_add_own", { account, team, ids, rights, replace }),
  /** The fonts the person installed themselves; those of the system are not shared. */
  teamFontChoices: () => invoke<TeamFontChoice[]>("team_font_choices"),
  /** Stops what is being added to a team or brought into the project from one. */
  teamCancel: () => invoke<void>("team_cancel"),
  teamRenameItem: (account: string, team: string, item: string, name: string) => invoke<void>("team_rename_item", { account, team, item, name }),
  /** Puts items into the team's trash, or with `away` false back from it within 30 days. */
  teamTrashItems: (account: string, team: string, items: string[], away: boolean) => invoke<void>("team_trash_items", { account, team, items, away }),
  /** Deletes an item for good. Admins only, and only online. */
  teamPurgeItem: (account: string, team: string, item: string) => invoke<void>("team_purge_item", { account, team, item }),
  teamEmptyTrash: (account: string, team: string) => invoke<void>("team_empty_trash", { account, team }),
  /** The earlier versions of an item, newest first. Needs the internet. */
  teamItemHistory: (account: string, team: string, item: string) => invoke<TeamRevision[]>("team_item_history", { account, team, item }),
  teamRevertItem: (account: string, team: string, item: string, revision: number) => invoke<void>("team_revert_item", { account, team, item, revision }),
  /** Tries the changes the account refused once more. */
  teamRetry: (account: string, team: string) => invoke<void>("team_retry", { account, team }),
  /** Drops the person's own change of an item that the account does not have. */
  teamDiscardChange: (account: string, team: string, item: string) => invoke<void>("team_discard_change", { account, team, item }),
  /** Puts an image, a sound or a song in the open project as one undo step, at `startUs` or in place of what the clip plays. */
  teamUseItem: (account: string, team: string, item: string, startUs: number, epoch: string, clipId?: string) =>
    invoke<Snapshot>("team_use_item", { account, team, item, startUs: Math.round(startUs), clipId, expectedEpoch: epoch }),
  /** The rules and values of the team's style with who changed them, and what agents propose; `team-style-changed` tells each change. */
  teamStyle: (account: string, team: string) => invoke<TeamStyle>("team_style", { account, team }),
  /** One change by the person; resolves with the style as it is then. STYLE_CHANGED when it says something else than they saw. */
  teamStyleAct: (account: string, team: string, action: TeamStyleAction) => invoke<TeamStyle>("team_style_act", { account, team, action }),
  /** What of the person's own style can go to a team, exactly as it would. */
  teamOwnStyle: () => invoke<OwnStyle>("team_own_style"),
  /** Makes a LUT or a caption style ready for an edit that names it. */
  teamReadyItem: (account: string, team: string, item: string) => invoke<TeamReady>("team_ready_item", { account, team, item }),
  /** The team's templates as the templates page lists them, with ids `team:<item>`; `templatePictures` draws their cards. */
  teamTemplates: (account: string, team: string) => invoke<TemplateInfo[]>("team_templates", { account, team }),
  /** What sharing the person's own template takes: videos to make empty shots, sounds to say the origin of, what goes along and what stays. */
  teamSharePlan: (account: string, team: string, id: string, choices: ShareChoices) => invoke<SharePlan>("team_share_plan", { account, team, id, choices }),
  /** Resolves with the item's id. TEMPLATE_HAS_VIDEO and SOUND_ORIGIN while the plan still asks, TEMPLATE_EXISTS while the name is taken. */
  teamShareTemplate: (account: string, team: string, id: string, choices: ShareChoices, rights: boolean, replace = false) =>
    invoke<string>("team_share_template", { account, team, id, choices, rights, replace }),
  /** Whether the person agreed to check the rights to songs from YouTube, and what downloads them here. */
  songSetup: () => invoke<SongSetup>("song_setup"),
  /** The songs of the open project with silence in their place. */
  missingSongs: (epoch: string) => invoke<MissingSong[]>("missing_songs", { expectedEpoch: epoch }),
  /** Puts the song in place of its silence as one undo step, downloading it first, with `sound-progress` under `assetId`; `teamCancel` stops it. */
  bringBackSong: (assetId: string, epoch: string) => invoke<Snapshot>("bring_back_song", { assetId, expectedEpoch: epoch }),
  /** The fonts of the open project of which this computer keeps another version than its team's. */
  otherFontVersions: (epoch: string) => invoke<string[]>("other_font_versions", { expectedEpoch: epoch }),
  /** The bytes of a font the team shares, to show it in its own face. */
  teamFont: (account: string, team: string, item: string) => invoke<ArrayBuffer>("team_font", { account, team, item }),
  /** A new project of the team from one of its templates, opened at once; songs that did not come are silence (`missingSongs`). */
  teamNewProject: (account: string, team: string, item: string) => invoke<Snapshot>("team_new_project", { account, team, item }),
  /** Makes the open video one of a team, or with null a personal one: no undo step, and refused with RUN_ACTIVE while AI edits. */
  setProjectTeam: (inTeam: InTeam, epoch: string) => invoke<Snapshot>("set_project_team", { ...inTeam, expectedEpoch: epoch }),
  newProject: (width: number, height: number, inTeam: InTeam = null) => invoke<Snapshot>("new_project", { width, height, ...inTeam }),
  maximizeWindow: () => invoke<void>("maximize_window"),
  /** While the editor is shown, closing the window goes back to the projects (`close-to-home`). */
  setEditorShown: (shown: boolean) => invoke<void>("set_editor_shown", { shown }),
  /** `readOnly` opens a project a newer Nuzky saved, which opening it to edit refuses with NEWER_PROJECT, to look at. */
  /** What was said about settings files Nuzky kept aside because they were not valid, once each. */
  settingsSetAside: () => invoke<string[]>("settings_set_aside"),
  openProject: (path: string, readOnly?: boolean, allowServers?: string[]) => invoke<Snapshot>("open_project", { path, readOnly, allowServers }),
  /** The servers its media is on that the user has not allowed yet, which opening it refuses with NETWORK_MEDIA. */
  projectServers: (path: string) => invoke<string[]>("project_servers", { path }),
  /** A new project with the media on its timeline, in the format of the first picture. */
  newProjectFromMedia: (paths: string[], inTeam: InTeam = null) =>
    invoke<{ snapshot: Snapshot; added: string[]; failed: { path: string; error: string }[]; silent: { path: string; error: string }[] }>("new_project_from_media", { paths, ...inTeam }),
  /** The CapCut draft in that folder as a new project, opened at once; the draft stays as it was. */
  listTemplates: () => invoke<TemplateInfo[]>("list_templates"),
  /** The picture of a template's card as a data URL; null when it cannot be drawn. */
  templatePictures: (id: string) => invoke<TemplatePictures>("template_pictures", { id }),
  /** What saving the project at `path` as a template would keep and leave out. */
  templatePlan: (path: string) => invoke<TemplatePlan>("template_plan", { path }),
  /** `empty`: the clips that become empty shots, with what belongs there. */
  saveTemplate: (path: string, name: string, empty: EmptyClip[], replace: boolean) => invoke<TemplateInfo>("save_template", { path, name, empty, replace }),
  newProjectFromTemplate: (id: string, inTeam: InTeam = null) => invoke<Snapshot>("new_project_from_template", { id, ...inTeam }),
  importTemplate: (path: string) => invoke<TemplateInfo>("import_template", { path }),
  exportTemplate: (id: string, path: string) => invoke<void>("export_template", { id, path }),
  renameTemplate: (id: string, name: string) => invoke<TemplateInfo>("rename_template", { id, name }),
  trashTemplate: (id: string) => invoke<void>("trash_template", { id }),
  openCapCutDraft: (path: string, inTeam: InTeam = null) => invoke<Snapshot>("open_capcut_draft", { path, ...inTeam }),
  /** A PNG data URL of the picture CapCut keeps of a draft, or null. */
  capCutDraftCover: (path: string) => invoke<string | null>("capcut_draft_cover", { path }),
  library: () => invoke<Library>("library"),
  /** The project's picture, or null when it has none. */
  projectPoster: (path: string) => invoke<ProjectPoster | null>("project_poster", { path }),
  /** A frame of the timeline as a PNG data URL, or null when it cannot be drawn. */
  exportPicture: (timelineId: string, epoch: string) => invoke<string | null>("export_picture", { timelineId, expectedEpoch: epoch }),
  searchSaid: (query: string, collection: string | null = null) => invoke<Said>("search_said", { query, collection }),
  /** For a project that is not open; the open one is renamed with an edit. */
  renameProject: (path: string, name: string) => invoke<void>("rename_project", { path, name }),
  /** Returns the copy's path. */
  /** Takes the team off a closed project of a team one left. */
  makeProjectPersonal: (path: string) => invoke<void>("make_project_personal", { path }),
  duplicateProject: (path: string) => invoke<string>("duplicate_project", { path }),
  trashProjects: (paths: string[]) => invoke<void>("trash_projects", { paths }),
  restoreProjects: (paths: string[]) => invoke<void>("restore_projects", { paths }),
  createCollection: (name: string) => invoke<Collection>("create_collection", { name }),
  renameCollection: (id: string, name: string) => invoke<void>("rename_collection", { id, name }),
  deleteCollection: (id: string) => invoke<DeletedCollection>("delete_collection", { id }),
  restoreCollection: (deleted: DeletedCollection) => invoke<void>("restore_collection", { deleted }),
  /** null takes the projects out of their collection. */
  setCollection: (paths: string[], collection: string | null) => invoke<void>("set_collection", { paths, collection }),
  /** The sound effects built into Nuzky. */
  soundLibrary: () => invoke<Sound[]>("sound_library"),
  /** One page of online results; only the query leaves the computer. */
  soundSearch: (query: string, kind: SoundKind, page: number) => invoke<SoundPage>("sound_search", { query, kind, page }),
  /** Has ChatGPT or ElevenLabs make a sound and keeps it in the library; `soundCancel("make-sound")` stops it. */
  soundMake: (maker: SoundMaker, description: string, kind: SoundKind, seconds: number) => invoke<Sound>("sound_make", { maker, description, kind, seconds }),
  /** What dubbing the open timeline takes; nothing is sent. */
  dubPlan: (expectedEpoch?: string) => invoke<DubPlan>("dub_plan", { expectedEpoch }),
  /** Dubs the open timeline as a job; the timeline in the other language is added when it is done. */
  startDub: (request: DubRequest, expectedEpoch?: string) => invoke<string>("start_dub", { request, expectedEpoch }),
  /** The ElevenLabs account the user connected, with its credits, or null. */
  elevenLabsAccount: () => invoke<ElevenLabsAccount | null>("elevenlabs_account"),
  /** Keeps the API key once ElevenLabs accepts it; the key never comes back. */
  elevenLabsConnect: (key: string) => invoke<ElevenLabsAccount>("elevenlabs_connect", { key }),
  /** Asks ElevenLabs for the account's voices again; `voices` then lists them. */
  elevenLabsVoices: () => invoke<void>("elevenlabs_voices"),
  elevenLabsDisconnect: () => invoke<void>("elevenlabs_disconnect"),
  /** The video of a YouTube or YouTube Music link as a sound, looked up through the user's yt-dlp. */
  soundLink: (url: string) => invoke<Sound>("sound_link", { url }),
  /** Songs from YouTube links that any project added, sounds ChatGPT made and the user's own, newest first; they play and add without the network. */
  soundDownloaded: () => invoke<Sound[]>("sound_downloaded"),
  /** Copies the user's own sound files into the library. */
  soundImport: (paths: string[], kind: SoundKind) => invoke<SoundImport>("sound_import", { paths, kind }),
  /** Takes the user's own sound off the library's list, or puts it back; projects that use it keep it. */
  soundListOwn: (id: string, listed: boolean) => invoke<void>("sound_list_own", { id, listed }),
  /** Downloads yt-dlp from its GitHub releases; progress comes as `sound-progress` for "yt-dlp", `soundCancel("yt-dlp")` stops it. */
  installYtdlp: () => invoke<void>("install_ytdlp"),
  ytdlpDownloaded: () => invoke<boolean>("ytdlp_downloaded"),
  /** The user read that the rights to music from YouTube links are theirs; asked only once. */
  confirmYoutubeRights: () => invoke<SoundSettings>("confirm_youtube_rights"),
  /** Plays a sound, downloading it first when needed; `sound-preview-ended` names it when it is over. */
  soundPreview: (id: string) => invoke<PreviewStarted>("sound_preview", { id }),
  soundStop: () => invoke<void>("sound_stop"),
  /** Stops downloading a sound being added. */
  soundCancel: (id: string) => invoke<void>("sound_cancel", { id }),
  /** Adds the sound at `startUs` on an audio track, as one undo step. */
  /** `underSpeech`: it gets quieter whenever someone speaks, in the same undo step. */
  soundAdd: (id: string, startUs: number, underSpeech: boolean, epoch: Epoch, clipId?: string) => invoke<Snapshot>("sound_add", { id, startUs: Math.round(startUs), underSpeech, clipId, expectedEpoch: epoch }),
  /** Nuzky's own stickers and the emoji, in the order the Text tab shows them. */
  stickerCatalog: () => invoke<StickerCatalog>("sticker_catalog"),
  /** Keys of the emoji and stickers that match, best first. */
  stickerSearch: (query: string) => invoke<string[]>("sticker_search", { query }),
  /** PNG data URLs of `keys` drawn `px` wide, in the same order; "" for an unknown key. */
  stickerThumbs: (keys: string[], px: number) => invoke<string[]>("sticker_thumbs", { keys, px }),
  stickerAdd: (key: string, startUs: number, epoch: Epoch) => invoke<Snapshot>("sticker_add", { key, startUs: Math.round(startUs), expectedEpoch: epoch }),
  /** The credits the video's description needs; null when no CC BY sound is heard in it. */
  soundCredits: (epoch: Epoch) => invoke<string | null>("sound_credits", { expectedEpoch: epoch }),
  soundSettings: () => invoke<SoundSettings>("sound_settings"),
  importShortcuts: (path: string) => invoke<ImportedKeys>("import_shortcuts", { path }),
  /** The video a YouTube link points at. */
  youtubeVideoLink: (url: string) => invoke<YoutubeVideo>("youtube_video_link", { url }),
  /** Downloads the whole video, with `youtube-video-progress`, and starts its own preview. */
  youtubeVideoFetch: (id: string) => invoke<VideoPreview>("youtube_video_fetch", { id }),
  youtubeVideoCancel: () => invoke<void>("youtube_video_cancel"),
  /** Adds the video, or its part with up to 3 s hidden around it, to the media as one undo step. */
  youtubeVideoAdd: (video: YoutubeVideo, part: Part | null, addId: string, epoch: Epoch) =>
    invoke<Snapshot>("youtube_video_add", { video, part, addId, expectedEpoch: epoch }),
  youtubeVideoStopAdd: (addId: string) => invoke<void>("youtube_video_stop_add", { addId }),
  youtubePreviewClose: () => invoke<void>("youtube_preview_close"),
  youtubePreviewPlay: () => invoke<void>("youtube_preview_play"),
  /** Why the dialog's preview cannot draw; later changes come as `youtube-preview-error`. */
  youtubePreviewError: () => invoke<string | null>("youtube_preview_error"),
  youtubePreviewPause: () => invoke<void>("youtube_preview_pause"),
  youtubePreviewSeek: (tUs: number) => invoke<void>("youtube_preview_seek", { tUs: Math.round(tUs) }),
  youtubePreviewResize: (width: number, height: number) => invoke<void>("youtube_preview_resize", { width, height }),
  /** Plays a media item in a preview of its own, frames on the returned socket, playback as `source-transport`. */
  sourcePreviewOpen: (assetId: string) => invoke<VideoPreview>("source_preview_open", { assetId }),
  sourcePreviewClose: () => invoke<void>("source_preview_close"),
  sourcePreviewPlay: () => invoke<void>("source_preview_play"),
  sourcePreviewPause: () => invoke<void>("source_preview_pause"),
  sourcePreviewSeek: (tUs: number) => invoke<void>("source_preview_seek", { tUs: Math.round(tUs) }),
  sourcePreviewResize: (width: number, height: number) => invoke<void>("source_preview_resize", { width, height }),
  youtubeFilmstrip: (fromUs: number, intervalUs: number, count: number) =>
    invoke<Filmstrip>("youtube_filmstrip", { fromUs: Math.round(fromUs), intervalUs: Math.max(1, Math.round(intervalUs)), count }),
  /** `key`: a new Freesound key, "" to remove it, undefined to keep it. */
  setSoundSettings: (freesound: boolean, key?: string) => invoke<SoundSettings>("set_sound_settings", { freesound, key: key ?? null }),
  openSoundPage: (url: string) => invoke<void>("open_sound_page", { url }),
  /** Without `replaceExisting` an existing file is kept and the export fails with DESTINATION_EXISTS. */
  /** CC BY sounds and footage bring `<name>.credits.txt`; without `replaceCredits` an existing one fails with CREDITS_EXIST. */
  /** With `options.srt` the captions go beside it as `.srt`; without `replaceCaptions` existing ones fail with CAPTIONS_EXIST. */
  startExport: (path: string, options: ExportRequest, epoch: Epoch, replaceExisting: boolean, replaceCredits = false, replaceCaptions = false, replaceChapters = false) =>
    invoke<string>("start_exports", { files: [{ path, options }], expectedEpoch: epoch, replaceExisting, replaceCredits, replaceCaptions, replaceChapters }),
  /** Exports several timelines one after another as one job; each `replace` answers for all the files. */
  startExports: (files: ExportFile[], epoch: Epoch, replaceExisting: boolean, replaceCredits = false, replaceCaptions = false, replaceChapters = false) =>
    invoke<string>("start_exports", { files, expectedEpoch: epoch, replaceExisting, replaceCredits, replaceCaptions, replaceChapters }),
  /** Saves only the captions as `.srt` beside `path` (`reel.srt`, or `reel.cs.srt` and `reel.en.srt`) and returns the files. */
  exportCaptions: (path: string, replaceExisting: boolean, epoch: Epoch) =>
    invoke<string[]>("export_captions", { path, replaceExisting, expectedEpoch: epoch }),
  /** The `.srt` files the captions would be saved as beside `path`; none without captions. */
  captionFiles: (path: string) => invoke<string[]>("caption_files", { path }),
  /** What exporting the timeline for another editor to `path` would write and leave out, without writing it. */
  timelineExportPlan: (format: TimelineFormat, path: string) => invoke<TimelineExport>("timeline_export_plan", { format, path }),
  /**
   * The timeline for another editor, with its captions beside it as `.srt`. The file is replaced only with `replaceTimeline`
   * and the captions files only with `replaceCaptions`; otherwise OUTPUT_EXISTS names the files there.
   */
  exportTimeline: (format: TimelineFormat, path: string, replaceTimeline: boolean, replaceCaptions: boolean, epoch: Epoch) =>
    invoke<TimelineExport>("export_timeline", { format, path, replaceTimeline, replaceCaptions, expectedEpoch: epoch }),
  /** What each format offers at the size and frame rate of `options`. */
  exportFormats: (options: ExportRequest) => invoke<FormatOffer[]>("export_formats", { options }),
  /** Why the project cannot export in HDR, as a sentence; null when it can. */
  exportHdrUnavailable: () => invoke<string | null>("export_hdr_unavailable"),
  /** What is already at `path`, which an export would replace only when asked to; null when nothing is there. */
  exportDestination: (path: string) => invoke<ExportDestination | null>("export_destination", { path }),
  /** Opens a file an export wrote in the system's app for it; any other file is refused. */
  openExport: (path: string) => invoke<void>("open_export", { path }),
  filmstrip: (assetId: string) => invoke<Filmstrip | null>("filmstrip", { assetId }),
  /** The colour of the green or blue screen of each clip; null where none is found. */
  findScreens: (clipIds: string[], epoch: Epoch) => invoke<(string | null)[]>("find_screens", { clipIds, expectedEpoch: epoch }),
  /** The clip's colour as recorded at a point of its whole upright picture, 0..1 each way. */
  pickScreenColor: (clipId: string, tUs: number, at: [number, number], epoch: Epoch) =>
    invoke<string>("pick_screen_color", { clipId, tUs: Math.round(tUs), at, expectedEpoch: epoch }),
  layerBounds: (tUs: number) => invoke<LayerBounds[]>("layer_bounds", { tUs: Math.round(tUs) }),
  /** What a recap of an AI run, or with null of everything cut since the import, would count and how long it is. */
  recapInfo: (runId: string | null, epoch: Epoch) => invoke<RecapInfo>("recap_info", { runId, expectedEpoch: epoch }),
  startRecap: (out: string, runId: string | null, endCard: boolean, epoch: Epoch, replaceExisting: boolean, replaceCredits: boolean) =>
    invoke<string>("start_recap", { out, runId, endCard, replaceExisting, replaceCredits, expectedEpoch: epoch }),
  cancelJob: (id: string) => invoke<void>("cancel_job", { id }),
  speechModels: () => invoke<SpeechModel[]>("speech_models"),
  /** What Get set up needs to know to offer the models for `language`: the GPU, the word timing model, what is missing and the free space. */
  speechSetup: (language: string) => invoke<SpeechSetup>("speech_setup", { language }),
  /** Keeps the spoken language the user picked, in which agents recognise speech too. */
  pickSpeechLanguage: (language: string) => invoke<void>("pick_speech_language", { language }),
  /** Keeps the model the user picked, for agents too; the one Nuzky would use for `language` lets Nuzky choose again. */
  pickSpeechModel: (model: string, language: string) => invoke<void>("pick_speech_model", { model, language }),
  /** Whether ElevenLabs recognises speech, what it would charge for the speech of `clipIds` or the whole video, and whether this computer falls short with `model`. */
  onlineSpeech: (model: string, language: string, clipIds: string[] | null) => invoke<OnlineSpeech>("online_speech", { model, language, clipIds }),
  /** On keeps that the user agreed to have speech recognised by ElevenLabs from now on. */
  setOnlineSpeech: (on: boolean) => invoke<void>("set_online_speech", { on }),
  /** Whether to say now that a crash moved speech recognition to the processor; true once a crash. */
  speechCardNotice: () => invoke<boolean>("speech_card_notice"),
  /** Whether to say now that the model Fast is gone; true once, to somebody who had it. */
  retiredModelNotice: () => invoke<boolean>("retired_model_notice"),
  /** Recognises speech on the graphics card again after it crashed Nuzky. */
  useSpeechCard: () => invoke<void>("use_speech_card"),
  /** Downloads everything the first transcript of `language` with `model` needs, as the `speech-model:setup` job; refused with NO_SPACE when it does not fit. */
  startSpeechSetup: (model: string, language: string) => invoke<string>("start_speech_setup", { model, language }),
  /** Download starts the download an agent waits for, for the speech model of `model`; false tells the agent the user said not now. */
  answerModelQuestion: (id: string, download: boolean, model?: string) => invoke<void>("answer_model_question", { id, download, model }),
  /** Whether the face and person models covers need, or with "background" the person model of clip backgrounds,
   * can run here, are installed and what is left to download. */
  visionModels: (set?: "background" | "person" | "eyes" | "face" | "separation" | "enhance" | "object") => invoke<VisionModels>("vision_models", { set }),
  /** The person and face models exporting the open project would download first, as its clip backgrounds and eye contact need them. */
  exportModels: (epoch: Epoch) => invoke<ExportModels>("export_models", { expectedEpoch: epoch }),
  /** Downloads the missing cover models (or the "background" set) as a `vision-models` job; `repair` downloads damaged ones again too. */
  startVisionModels: (repair = false, set?: "background" | "person" | "eyes" | "face" | "separation" | "enhance" | "object") => invoke<string>("start_vision_models", { repair, set }),
  /** The voices that read text aloud; fails when none can speak on this computer. */
  voices: () => invoke<VoiceInfo[]>("voices").then(spoken),
  /** Has the voice say its sample, which comes with Nuzky, as `soundPreview` plays a sound under the name `id`. */
  voiceSample: (voice: string, id: string) => invoke<PreviewStarted>("voice_sample", { voice, id }),
  /** Keeps that the person agreed to the voice's terms, without which its download is refused. */
  agreeToVoiceTerms: (voice: string) => invoke<void>("agree_to_voice_terms", { voice }),
  /** Downloads the voice, going on where it stopped, as the job `voice-model:<voice>`; it fails with NO_SPACE when it does not fit. */
  startVoiceDownload: (voice: string) => invoke<string>("start_voice_download", { voice }),
  /** Another text for the person to read; only a recording of the last one becomes their voice. */
  ownVoiceText: () => invoke<OwnVoiceText>("own_voice_text"),
  /** What making a voice needs, and whether it can be made here. */
  ownVoiceSetup: () => invoke<OwnVoiceSetup>("own_voice_setup"),
  /** Downloads it as the job `voice-model:own`. */
  startOwnVoiceDownload: () => invoke<string>("start_own_voice_download"),
  /** Removes that model; the voices made with it stay and speak again once it is back. */
  removeOwnVoiceModel: () => invoke<void>("remove_own_voice_model"),
  /** Keeps what the open microphone hears, in memory alone, until `startOwnVoice` or `ownVoiceRecordDiscard`. */
  ownVoiceRecordStart: () => invoke<void>("own_voice_record_start"),
  ownVoiceRecordDiscard: () => invoke<void>("own_voice_record_discard"),
  /** Ends the recording and makes a voice of it as an `own-voice` job, whose output is its `VoiceInfo`. */
  startOwnVoice: () => invoke<string>("start_own_voice"),
  /** Removes the voice and those that share its model, or a person's own alone, and answers what is left. */
  removeVoice: (voice: string) => invoke<VoiceInfo[]>("remove_voice", { voice }).then(spoken),
  /** Reads the text aloud as a `speech` job, getting the voice first; its output names the sound for `speechPlay`. */
  startSpeechPreview: (text: string, voice: string) => invoke<string>("start_speech_preview", { text, voice }),
  /** Why no voice may read the text, when it is in a language none speaks. */
  noVoiceFor: (text: string, voice: string) => invoke<NoVoice | null>("no_voice_for", { text, voice }),
  /** Whether reading the clip again changes captions too. */
  speechCaptioned: (clipId: string) => invoke<boolean>("speech_captioned", { clipId }),
  speechPlay: (sound: string, id: string) => invoke<PreviewStarted>("speech_play", { sound, id }),
  /** Reads the text aloud onto the timeline at `startUs`, or in the place of `clipId`, as a `speech` job; its output says which step to undo. */
  startSpeech: (text: string, voice: string, startUs: number, clipId: string | null, captions: boolean, epoch: Epoch) =>
    invoke<string>("start_speech", { text, voice, startUs, clipId, captions, expectedEpoch: epoch }),
  /** Splits the sound of the clips into voice and background as a `split-sound` job, getting the model first; its output says which step to undo. */
  startSplitSound: (clipIds: string[], epoch: Epoch) => invoke<string>("start_split_sound", { clipIds, expectedEpoch: epoch }),
  /** The files whose clips play the voice or the background alone and that are not split on this computer yet. */
  stemsMissing: () => invoke<string[]>("stems_missing"),
  /** The cover of `format` `width` pixels wide, drawn as the export draws it, or `draft` in its place; `refreshMask` looks for a mask a job just made. */
  coverView: async (format: ThumbnailFormat, width: number, refreshMask: boolean, draft: Thumbnail | null) => {
    const buffer = await invoke<ArrayBuffer>("cover_view", { format, width: Math.round(width), refreshMask, draft });
    const length = new DataView(buffer).getUint32(0, true);
    const view = JSON.parse(new TextDecoder().decode(new Uint8Array(buffer, 4, length))) as CoverView;
    return { view, rgba: new Uint8ClampedArray(buffer, 4 + length, view.width * view.height * 4) };
  },
  /** Frees the cover renderer once the cover editor closes. */
  coverClose: () => invoke<void>("cover_close"),
  /** Pick for me: downloads the models on first use, picks frames for `format` and masks the person in the best, as a `cover` job. */
  startCoverPick: (format: ThumbnailFormat, epoch: Epoch) => invoke<string>("start_cover_pick", { format, expectedEpoch: epoch }),
  startFaceCheck: (epoch: Epoch) => invoke<string>("start_face_check", { expectedEpoch: epoch }),
  startReframe: (width: number, height: number, clipIds: string[] | null, epoch: Epoch) =>
    invoke<string>("start_reframe", { width, height, clipIds, expectedEpoch: epoch }),
  /** Follows `region` (left, top, width, height in fractions of the clip's upright picture at `atUs`) as a `follow` job. */
  startFollow: (clipId: string, atUs: number, region: [number, number, number, number], epoch: Epoch) =>
    invoke<string>("start_follow", { clipId, atUs, region, expectedEpoch: epoch }),
  /** Masks the person in the frame at `timeUs`, downloading the mask model on first use. */
  startCoverMask: (timeUs: number, image: string | null, epoch: Epoch) =>
    invoke<string>("start_cover_mask", { timeUs: Math.round(timeUs), image, expectedEpoch: epoch }),
  /** Without `replaceExisting` an existing file is kept and the export fails with DESTINATION_EXISTS. */
  startCoverExport: (format: ThumbnailFormat, path: string, replaceExisting: boolean, epoch: Epoch) =>
    invoke<string>("start_cover_export", { format, path, replaceExisting, expectedEpoch: epoch }),
  /** Captions for the whole video, or only over `clipIds`, keeping the other captions; `maxWords` null makes what the captions there have, else what suits the video's shape. */
  startCaptions: (
    model: string,
    language: string,
    look: { style: TextStyle; animIn: Animation | null; animOut: Animation | null },
    maxWords: number | null,
    clipIds: string[] | null,
    refresh: boolean,
    anyModel: boolean,
    epoch: Epoch,
  ) => invoke<string>("start_captions", { request: { model, language, ...look, maxWords, clipIds }, refresh, anyModel, expectedEpoch: epoch }),
  /** The user's own caption styles, kept beside the projects; each change returns the list. */
  captionStyles: () => invoke<CaptionPreset[]>("caption_styles"),
  saveCaptionStyle: (style: CaptionPreset) => invoke<CaptionPreset[]>("save_caption_style", { style }),
  renameCaptionStyle: (from: string, to: string) => invoke<CaptionPreset[]>("rename_caption_style", { from, to }),
  deleteCaptionStyle: (name: string) => invoke<CaptionPreset[]>("delete_caption_style", { name }),
  /** Names the user saved for speech recognition to spell their way, oldest first. */
  savedNames: () => invoke<string[]>("saved_names"),
  saveName: (name: string) => invoke<string[]>("save_name", { name }),
  renameName: (from: string, to: string) => invoke<string[]>("rename_name", { from, to }),
  deleteName: (name: string) => invoke<string[]>("delete_name", { name }),
  /** Recognises the heard media without a transcript, or all of it with `refresh`; stops with MODEL_WEAK when the model writes nonsense in the language heard, unless `anyModel`. */
  startTranscript: (model: string, language: string, refresh: boolean, anyModel: boolean, epoch: Epoch) =>
    invoke<string>("start_transcript", { model, language, refresh, anyModel, expectedEpoch: epoch }),
  /**
   * The timeline's speech, its pauses and what Remove retakes and pauses cuts at the slider's step `level`, with pauses
   * `speed` times faster instead of cut unless it is null.
   */
  transcriptView: (level: number, speed: number | null = null) => invoke<TranscriptView>("transcript_view", { level, speed }),
  /** The slider's step from Natural (1) to Aggressive (5) and where it comes from. */
  cutLevel: () => invoke<CutLevel>("cut_level"),
  /** Keeps the slider's step for every personal project, or in one of a team for it alone. */
  setCutLevel: (level: number, epoch: Epoch) => invoke<CutLevel>("set_cut_level", { level, expectedEpoch: epoch }),
  /** The transcript as the panel shows it, in paragraphs, each led by the time of its first word with `timed`. */
  transcriptText: (timed: boolean, epoch: Epoch) => invoke<string>("transcript_text", { timed, expectedEpoch: epoch }),
  /** Saves `transcriptText` at `path`; without `replaceExisting` an existing file fails with OUTPUT_EXISTS. */
  saveTranscript: (path: string, timed: boolean, replaceExisting: boolean, epoch: Epoch) =>
    invoke<void>("save_transcript", { path, timed, replaceExisting, expectedEpoch: epoch }),
  /** The project's chapters where the video plays them now, and the list for YouTube. */
  chapterList: () => invoke<ChapterList>("chapter_list"),
  /** The language most of the timeline's speech was recognised in, such as "cs"; null before any is recognised. */
  speechLanguage: () => invoke<string | null>("speech_language"),
  /** Inclusive word index ranges and the hesitations after these words, as one undo step. */
  cutWords: (key: string, ranges: [number, number][], hesitations: number[], level: number, epoch: Epoch) =>
    invoke<TranscriptCut>("cut_words", { key, delete: ranges, hesitations, level, expectedEpoch: epoch }),
  /**
   * The view's pauses at the slider's step `level`, by index, or all of them, and the hesitations after these words and
   * the view's pauses sped up `sped`, by index; with `speed` the pauses play that many times faster instead.
   */
  removePauses: (key: string, level: number, only: number[] | null, hesitations: number[], sped: number[], speed: number | null, epoch: Epoch) =>
    invoke<TranscriptCut>("remove_pauses", { key, level, only, hesitations, sped, speed, expectedEpoch: epoch }),
  /**
   * What the retake analysis suggests deleting, every hesitation and every pause the slider's step `level` shortens, as
   * one undo step; with `speed` those pauses play that many times faster instead.
   */
  removeRetakes: (key: string, level: number, speed: number | null, epoch: Epoch) => invoke<TranscriptCut>("remove_retakes", { key, level, speed, expectedEpoch: epoch }),
  /**
   * Keeps take `take` of the view's take group `group` and cuts the other takes at the slider's step `level`, as one undo
   * step; with `speed` the pauses that come back stay, to be sped up.
   */
  chooseTake: (takesKey: string, group: number, take: number, level: number, speed: number | null, epoch: Epoch) =>
    invoke<TakeChosen>("choose_take", { key: takesKey, group, take, level, speed, expectedEpoch: epoch }),
  /** Words by view index, the text they should read and the text the view shows, with the captions that show them, as one undo step. */
  correctWords: (key: string, corrections: { i: number; text: string; expected: string }[], epoch: Epoch) =>
    invoke<WordsCorrected>("correct_words", { key, corrections, expectedEpoch: epoch }),
  listFonts: () => invoke<FontFamilies>("list_fonts"),
  /** The weights a text in `family` can pick, 100 to 900; those of the font drawn instead when it is missing. */
  fontWeights: (family: string | null) => invoke<number[]>("font_weights", { family }),
  /** Sentences of the timeline said with emphasis, for a punch-in. */
  startZoomSuggestions: (epoch: Epoch) => invoke<string>("start_zoom_suggestions", { expectedEpoch: epoch }),
  /** The project's videos recorded with Record screen, with how many clicks each kept. */
  recordedClicks: () => invoke<RecordedClicks[]>("recorded_clicks"),
  /**
   * Zooms the clips in on their recorded clicks as one undo step, replacing their keyframes. `fresh`: clips just placed,
   * zoomed only when they are recordings with clicks and no keyframes.
   */
  zoomOnClicks: (clipIds: string[], fresh: boolean, epoch: Epoch) => invoke<ZoomedOnClicks>("zoom_on_clicks", { clipIds, fresh, expectedEpoch: epoch }),
  /** Punch-ins on inclusive word ranges of the view with `key`, as one undo step. */
  applyZooms: (key: string, zooms: { from: number; to: number; scale: number }[], epoch: Epoch) =>
    invoke<ZoomsApplied>("apply_zooms", { key, zooms, expectedEpoch: epoch }),
  /** Silent videos of the project played over the whole frame where the speaker names them. */
  suggestBroll: () => invoke<BrollSuggestions>("suggest_broll"),
  /** The chosen recordings over the whole frame of their words, as one undo step. */
  addBroll: (key: string, choices: BrollChoice[], epoch: Epoch) => invoke<Snapshot>("add_broll", { key, choices, expectedEpoch: epoch }),
  /** Other apps' windows, frontmost first; null where the desktop itself asks what to record, as on Wayland. */
  screenWindows: () => invoke<ScreenWindow[] | null>("screen_windows"),
  screenRecording: () => invoke<ScreenRecording | null>("screen_recording"),
  /** Records the whole screen, or `window`, until `screenRecordStop`. */
  screenRecordStart: (window: ScreenWindow | null) => invoke<ScreenRecording>("screen_record_start", { window }),
  /** `keep` adds the recording to the project's media as one undo step; otherwise it is deleted. */
  screenRecordStop: (keep: boolean, takeShape: boolean, epoch: Epoch) =>
    invoke<Snapshot | null>("screen_record_stop", { keep, takeShape, expectedEpoch: epoch }),
  /** Opens the microphone for the meter, which `voiceover-level` reports; resolves with its name. */
  voiceoverOpen: () => invoke<string>("voiceover_open"),
  /** Closes the microphone; a take still recording is deleted. */
  voiceoverClose: () => invoke<void>("voiceover_close"),
  voiceoverState: () => invoke<VoiceoverState>("voiceover_state"),
  /** Starts writing what the microphone hears, to go on the timeline at `startUs`. */
  voiceoverRecordStart: (startUs: number) => invoke<void>("voiceover_record_start", { startUs: Math.round(startUs) }),
  /** `keep` puts the take on the timeline where it started, as one undo step; otherwise it is deleted. */
  voiceoverRecordStop: (keep: boolean, epoch: Epoch) => invoke<Snapshot | null>("voiceover_record_stop", { keep, expectedEpoch: epoch }),
  /** Listens to the main track for long pauses as a `pauses` job; null when all of it is heard. `pauses-changed` says when more are known. */
  findPauses: (epoch: Epoch) => invoke<string | null>("find_pauses", { expectedEpoch: epoch }),
  /** `revision`: of the project the pauses lie on. */
  pausesView: (level: number, epoch: Epoch) => invoke<PausesView & { revision: number }>("pauses_view", { level, expectedEpoch: epoch }),
  captionGhosts: (epoch: Epoch) => invoke<CaptionGhost[]>("caption_ghosts_view", { expectedEpoch: epoch }),
  /** Finds the height the captions go at ahead of `previewCaptions`, which waits for it otherwise. */
  placeCaptions: (epoch: Epoch) => invoke<void>("place_captions", { expectedEpoch: epoch }),
  /**
   * Draws the project with the captions its words would get until `previewEdits`, whose `id` it shares: see-through, or
   * `solid`. `standIn` while nothing is transcribed is said at `atUs`.
   */
  previewCaptions: (id: number, look: TileLook, standIn: string | null, atUs: number, solid: boolean, epoch: Epoch) =>
    invoke<void>("preview_captions", { id, look, standIn, atUs: Math.round(atUs), solid, expectedEpoch: epoch }),
  /** Where the caption drawn last by `previewCaptions` shows, or null between captions. */
  previewCaptionBounds: (tUs: number, epoch: Epoch) => invoke<LayerBounds | null>("preview_caption_bounds", { tUs: Math.round(tUs), expectedEpoch: epoch }),
  /** Finds the beat of the song under `clipId` as a `beats` job; null when it is known already. */
  findBeats: (clipId: string, epoch: Epoch) => invoke<string | null>("find_beats", { clipId, expectedEpoch: epoch }),
  /** What each rhythm would cut; null while the song's beat is not known. Nothing changes. */
  beatPlans: (clipId: string, epoch: Epoch) => invoke<BeatPlans | null>("beat_plans", { clipId, expectedEpoch: epoch }),
  /** The main track cut to the song's beat as one undo step, replacing this clip's last cut while that is the newest step. */
  cutToBeat: (clipId: string, rhythm: Rhythm, keepVideoSound: boolean, epoch: Epoch) =>
    invoke<BeatCutDone>("cut_to_beat", { clipId, rhythm, keepVideoSound, expectedEpoch: epoch }),
  /** The reel candidate with the words `from` to `to`, measured as making it would cut it; nothing changes. */
  reelBounds: (id: string, from: number, to: number) => invoke<ReelCandidate>("reel_bounds", { id, from, to }),
  /** Finds reels without an AI as a `reels-find` job; they replace those not made yet, and its output is how many. */
  startFindReels: (epoch: Epoch) => invoke<string>("start_find_reels", { expectedEpoch: epoch }),
  /** A project of its own beside this one for each reel candidate, as a `reels` job; marked made here as one undo step. */
  startMakeReels: (ids: string[], canvas: ReelFraming, finish: ReelFinish, epoch: Epoch) =>
    invoke<string>("start_make_reels", { ids, canvas, finish, expectedEpoch: epoch }),
  /** A newer released version and whether this copy can install it itself, or null when this one is the latest. */
  checkForUpdate: () => invoke<{ version: string; canInstall: boolean } | null>("check_for_update"),
  /** Downloads the newer version, or with `backTo` that earlier one, and checks its signature; the backend keeps it for `restartToUpdate`. `progress` gets the percentage downloaded. */
  downloadUpdate: (backTo: string | null, progress: Channel<number>) => invoke<string>("download_update", { backTo, progress }),
  /** Whether this copy can install another version itself; asks nothing on the network. */
  canInstallUpdate: () => invoke<boolean>("can_install_update"),
  /** Saves the project, installs the downloaded update and restarts Nuzky; `note` goes to the restarted UI. True when work started meanwhile, which postpones the restart. */
  restartToUpdate: (note: string) => invoke<boolean>("restart_to_update", { note }),
  /** Stops the download, which then fails with CANCELLED, or drops the earlier version that waits for a restart. */
  cancelUpdate: () => invoke<void>("cancel_update"),
  /** The newest release's page in the browser, or `version`'s. */
  openReleasePage: (version: string | null) => invoke<void>("open_release_page", { version }),
  /** The idea form with this version filled in, or the author's X profile, in the browser. */
  openFeedback: (kind: FeedbackKind) => invoke<void>("open_feedback", { kind }),
  /** Rejects with the page's address when the browser does not open. */
  openWebPage: (page: WebPage) => invoke<void>("open_web_page", { page }),
  /** The bug report: version, system, graphics, the project's files, the last actions and the end of the log, without file names, folders, typed text or secrets. */
  diagnostics: () => invoke<string>("diagnostics"),
  /** Saves the report in the logs folder and opens the bug report form with `description` and a summary filled in; the saved file's name, and why the browser did not open. */
  reportBug: (description: string) => invoke<{ name: string; openError: string | null }>("report_bug", { description }),
  /** Shows a file in the system's file manager; `showInFolder` in folder.ts says when it cannot. */
  showInFolder: (path: string) => invoke<void>("show_in_folder", { path }),
  /** The folder a file dialog starts in, null to leave it to the system; `pickFiles` in pick.ts asks. Fails with FILE_DIALOG_MISSING: when the desktop has no file dialog. */
  fileDialogStart: (dialog: "files" | "folder" | "save", last: string | null) => invoke<string | null>("file_dialog_start", { dialog, last }),
  /** Shows the saved report in the file manager. */
  showBugReport: () => invoke<void>("show_bug_report"),
  openLogs: () => invoke<void>("open_logs"),
  /** Writes an error of the interface into the log. */
  logUiError: (message: string) => invoke<void>("log_ui_error", { message }),
  /** Help improve Nuzky: what Nuzky may send its author (src-tauri/src/telemetry.rs). */
  telemetryStatus: () => invoke<TelemetryStatus>("telemetry_status"),
  setTelemetry: (problems: boolean, conversations: boolean) => invoke<TelemetryStatus>("set_telemetry", { problems, conversations }),
  telemetryNotNow: () => invoke<void>("telemetry_not_now"),
  /** Deletes what this install sent from the server and turns both off. */
  deleteTelemetry: () => invoke<TelemetryStatus>("delete_telemetry"),
  /** The newest batches sent, in the file manager. */
  showTelemetry: () => invoke<void>("show_telemetry"),
  /** Sends the bug report to Nuzky's author at once, whether or not Problems and usage is on. */
  sendReport: (description: string) => invoke<void>("send_report", { description }),
  styleView: () => invoke<StyleView>("style_view"),
  /** EDIT.md as version `index` has it; null for one without a style. */
  styleVersion: (index: number) => invoke<string | null>("style_version", { index }),
  /** Whether the style is one an older Nuzky wrote, which `rewriteStyle` brings into today's form. */
  styleIsOld: () => invoke<boolean>("style_is_old"),
  /** Brings a style an older Nuzky wrote into today's form, with the agent the creator edits with; says how it ended. */
  rewriteStyle: (agent: AgentId, model: string | null) => invoke<StyleFormEnd>("rewrite_style", { agent, model }),
  styleAct: (action: StyleAction) => invoke<StyleView>("style_act", { action }),
  /** Learns from 1 to 3 recordings, each with the video cut from it, as a `style` job. */
  startStyleLearning: (pairs: StylePair[]) => invoke<string>("start_style_learning", { pairs }),
  /** What each timeline file from another editor offers to learn from, read at once. */
  styleReadTimelines: (paths: string[]) => invoke<TimelinePlan[]>("style_read_timelines", { paths }),
  /** CapCut's drafts, newest first: where CapCut keeps them on this computer, or in `folder`, which may be one draft. */
  styleCapCutDrafts: (folder: string | null) => invoke<CapCutDraft[]>("style_capcut_drafts", { folder }),
  /** Learns from timelines cut in another editor as a `style` job, which ends with EDIT.md as it would be. */
  startTimelineLearning: (paths: string[]) => invoke<string>("start_timeline_learning", { paths }),
  /** Makes what that job learned the style, as it showed it; STYLE_CHANGED when the style changed since. */
  styleUseLearned: (jobId: string) => invoke<StyleView>("style_use_learned", { jobId }),
  /** Measures a finished video, a file or a YouTube link, as a template; its job is a `style` job. */
  startTemplateLearning: (path: string | null, link: string | null) => invoke<string>("start_template_learning", { path, link }),
  templateView: (jobId: string) => invoke<TemplateView | null>("template_view", { jobId }),
  templatePreview: (jobId: string, leaveOut: string[]) => invoke<TemplatePreview>("template_preview", { jobId, leaveOut }),
  templateAddToStyle: (jobId: string, leaveOut: string[], seen: number) => invoke<StyleView>("template_add_to_style", { jobId, leaveOut, seen }),
  templateForProject: (jobId: string, leaveOut: string[]) => invoke<ProjectTemplate>("template_for_project", { jobId, leaveOut }),
  listPlugins: () => invoke<ListedPlugin[]>("list_plugins"),
  /** The plugin effects of the open project this computer draws without, and why. */
  effectIssues: () => invoke<EffectIssue[]>("effect_issues"),
  /** The project as the plugin's primary action's own edits would leave it, without changing it, or why it cannot; with the rows of its dynamic inputs and the tools it would run after its edits either way. */
  previewPlugin: (id: string, values: PluginValues, selection: string[], playheadUs: number) =>
    invoke<{ project: Project | null; error: string | null; items: Record<string, PluginRow[]>; tools: string[] }>("preview_plugin", { id, values, selection, playheadUs: Math.round(playheadUs) }),
  cancelPluginPreview: () => invoke<void>("cancel_plugin_preview"),
  /** One undo step; `snapshot` is null when the plugin changed nothing. `action` is the button pressed, the primary one when null. */
  runPlugin: (id: string, values: PluginValues, selection: string[], playheadUs: number, epoch: Epoch, action: string | null = null, file: string | null = null) =>
    invoke<{ snapshot: Snapshot | null; message: string | null }>("run_plugin", { id, values, action, selection, playheadUs: Math.round(playheadUs), expectedEpoch: epoch, file }),
  /** Lets the plugin reach the user's files, the internet and other apps while it is the version `key` names. */
  allowPluginAccess: (id: string, key: string) => invoke<void>("allow_plugin_access", { id, key }),
  /** Moves the plugin's folder to the Trash. */
  removePlugin: (id: string) => invoke<void>("remove_plugin", { id }),
  /** Shows the plugin's folder, or the plugins folder, in the file manager. */
  showPluginFolder: (id: string | null) => invoke<void>("show_plugin_folder", { id }),
  /** The plugin gallery's plugins and what installing each would do here; `refresh` reads its list from GitHub again. */
  galleryPlugins: (refresh: boolean) => invoke<GalleryPlugin[]>("gallery_plugins", { refresh }),
  /** The picture of one of a gallery plugin's looks, as a data URL. */
  galleryPreview: (id: string, look: string) => invoke<string>("gallery_preview", { id, look }),
  /** Installs it without running it; `replacing` is the state the user agreed to replace, whose folder goes to the Trash. */
  installGalleryPlugin: (id: string, key: string, replacing: GalleryState | null, progress: Channel<number>) =>
    invoke<GalleryPlugin[]>("install_gallery_plugin", { id, key, replacing, progress }),
  cancelGalleryInstall: () => invoke<void>("cancel_gallery_install"),
  /** Disk use by group. Clear keeps what the open project uses (`keptBytes`); `blocked` says why Clear waits. */
  storageUsage: () => invoke<StorageUsage>("storage_usage"),
  /** Clears a group Nuzky makes again by itself and returns the usage after it; fails with STORAGE_BUSY: while it waits for work. */
  clearStorage: (group: "sound" | "pictures" | "youtube" | "enhanced") => invoke<StorageUsage>("clear_storage", { group }),
  styleSettings: () => invoke<StyleSettings>("style_settings"),
  setStyleSettings: (settings: StyleSettings) => invoke<StyleSettings>("set_style_settings", { settings }),
  /** The plugin must be allowed again before its next run; a run already going finishes. */
  revokePluginAccess: (id: string) => invoke<void>("revoke_plugin_access", { id }),
  /** Deletes a downloaded speech model, also the one in use, after which Nuzky chooses again; fails with MODEL_IN_USE: while speech is recognised or a model downloads. */
  removeSpeechModel: (id: string) => invoke<SpeechModel[]>("remove_speech_model", { id }),
};

/** The error as the backend sent it, "CODE: detail" included; code checks use this. */
export function errorText(e: unknown): string {
  return typeof e === "string" ? e : e instanceof Error ? e.message : JSON.stringify(e);
}

/** What the backend's error codes mean for someone editing, with what to do next. */
const PLAIN: ErrorWords = {
  ...SHARED_WORDS,
  ...asItIs(
    "SCREEN_PERMISSION", "SCREEN_UNSUPPORTED", "MIC_MISSING", "MIC_PERMISSION", "VOICEOVER_BUSY", "SETTINGS_UNWRITABLE", "FLATPAK_FOLDER", "FILE_DIALOG_MISSING",
    "VOICES_UNAVAILABLE", "TIMELINE_GONE", "VOICE_NOT_HERE", "VOICE_LOST", "VOICE_STOPPED", "NOTHING_TO_SAY", "TEXT_TOO_LONG", "LANGUAGE_NOT_SPOKEN",
    "VOICE_NOT_DOWNLOADED", "NOTHING_HEARD", "NOT_AGREED", "OTHER_TEXT", "OTHER_PERSON", "NOT_ALIKE", "TEXT_MISSING", "TERMS_NOT_AGREED",
    "YTDLP_UNSUPPORTED", "YTDLP_CORRUPT", "NO_PICTURE",
  ),
  READ_ONLY: "This project is open to look at only. Edit a copy to change it.",
  SETTINGS_UNREADABLE: (detail) => `${sentence(detail.split(":")[0])}. Check that Nuzky's data folder can be read, then try again.`,
  SPEECH_MODEL_UNWRITABLE: "The captions model you picked could not be saved. Free up space on this computer, then pick it again.",
  RECORDING: "The screen is already being recorded.",
  SYNC_FAILED: "Nuzky couldn't reach your account. Check the connection, then try again.",
  SIGNED_OUT: "Sign in to your Nuzky account in Settings › Account first.",
  NOT_KEPT: "That version is older than 90 days and is no longer kept.",
  RESTORE_CHANGED: "It changed meanwhile. Check the preview, then restore again.",
  SPEECH_CHANGED: "The speech on the timeline changed meanwhile. Select the words again and retry.",
  TRANSCRIPT_MISSING: "Transcribe the timeline first, then try again.",
  NO_WORDS: "Transcribe the timeline first, then try again.",
  OUTPUT_EXISTS: "A file with that name appeared while exporting. Export again to replace it or choose another name.",
  DESTINATION_IN_USE: (detail) => `${detail.split(/[\\/]/).pop()} is open in another app. Close it there or export under another name.`,
  NOT_WRITABLE: `Nuzky isn't allowed to save in that folder. Export to another folder${WINDOWS ? ", or allow Nuzky in Windows Security › Ransomware protection" : ""}.`,
  UNKNOWN_VERSION: "That version is no longer kept. Open the list of versions again.",
  RUN_UNAVAILABLE: "The project as it was before or after this AI run is no longer kept, so its recap can't be made.",
  CANCELLED: "Cancelled.",
  NOT_INSTALLED: (detail) => sentence(detail.replace(/\.$/, "")) + ". Install it and sign in from a terminal.",
  APP_CLOSED: "Nuzky is closing, so this stopped.",
  JOB_FAILED: "The task stopped unexpectedly. Try again.",
  CRASHED: "Nuzky hit a bug and stopped. Try again, or report it with the megaphone next to Projects.",
  DOWNLOAD_FAILED: (detail) => `The ${detail.split(":")[0]} could not be downloaded. Check the internet connection and free disk space, then try again.`,
  DOWNLOAD_STALLED: "The download stopped. Check the internet connection, then try again.",
  NO_SPACE: (detail) => `There isn't enough free space for the download. Free up ${detail} more on this computer, then try again.`,
  OBJECT_MISSING: "A cut-out object isn't followed all the way. Choose Continue in the clip's Cut out object section.",
  MEDIA_MISSING: (detail) => `${detail.split(/[\\/]/).pop()} is missing. Relink it in Media, then try again.`,
  VISION_UNAVAILABLE:
    "Faces and people can't be found on this computer. You can still choose a cover frame yourself.",
  MODEL_MISSING: (detail) =>
    /^person (outline|recogniser) \(/.test(detail) && !detail.includes("subject mask")
      ? "The background needs the person model. Download it in the clip's Background section."
      : detail.startsWith("object model")
        ? "Cutting out an object needs its model. Download it in the clip's Cut out object section."
      : /^the (voice|model a voice)/.test(detail)
        ? "This voice isn't downloaded. Download it in Voiceover › Read aloud."
      : detail.includes("ggml-")
        ? "The model that recognises speech isn't downloaded. Download it in Settings › Models."
      : "The face and person models are not installed. Pick for me downloads them.",
  UNKNOWN_VOICE: "This Nuzky doesn't have that voice. Pick another one.",
  NOT_READ_ALOUD: "That speech is no longer on the timeline. Add the text as a new one.",
  INVALID_RANGE: "The cover's frame is past the end of the video now. Choose its frame again.",
  NAME_UNKNOWN: (detail) => sentence(detail) + ".",
  NAMES_UNREADABLE: "Your saved names could not be read, so transcription goes on without them.",
  NAMES_UNWRITABLE: "Your names could not be saved. Free up disk space, then try again.",
  STORE_UNREADABLE: "The saved transcripts could not be read. Transcribe the timeline again.",
  NO_MATCH: (detail) => `${sentence(detail.replace(/, so it was not cut from it$/, ""))}. Skipped.`,
  STYLE_CHANGED: "Your style changed in another window. Copy your text, then open the style again.",
  UNLICENSED: (detail) => sentence(detail) + ".",
  KEY_REJECTED: (detail) => `${detail} Check it under Where to search, the sliders button beside the search field.`,
  KEY_MISSING: "Add your Freesound API key under Where to search, the sliders button beside the search field.",
  CODEX_MISSING: (detail) => detail,
  CODEX_SIGNED_OUT: (detail) => detail,
  SOUND_NOT_OFFERED: (detail) => detail,
  SOUND_REFUSED: (detail) => detail,
  SOUND_FAILED: (detail) => detail,
  SOUND_SILENT: (detail) => detail,
  USAGE_LIMIT: (detail) => detail,
  INVALID_LINK: "That isn't a link to a YouTube or YouTube Music video. Copy the link from the video's Share button.",
  PLAYLIST: "That's a link to a playlist. Open one song and copy its link instead.",
  YTDLP_MISSING: "Music from YouTube needs yt-dlp. Download it under the link field in the Music tab.",
  YTDLP_DOWNLOAD_FAILED: (detail) => detail.replace(/ \(.*\)$/, ""),
  YTDLP_FAILED: "yt-dlp is installed but didn't start. Reinstall it, then try again.",
  YTDLP_OUTDATED: "The yt-dlp on this computer is out of date. Download Nuzky's own under the link field in the Music tab.",
  NOT_LEARNED: "What was learned is gone. Learn from the projects again.",
  NOT_MEASURED: "What was measured is gone. Measure the video again.",
  NOTHING_KEPT: "Turn on at least one thing the video teaches.",
  SIGN_IN_DENIED: "Signing in was cancelled in the browser. Continue with ChatGPT to try again.",
  SIGN_IN_TIMEOUT: "Nuzky stopped waiting for the browser after 5 minutes. Continue with ChatGPT to try again.",
  WRONG_ACCOUNT: (detail) => `That's another ChatGPT account. ${detail}`,
  KEYCHAIN_UNAVAILABLE:
    `Nuzky couldn't use the system keychain for your ChatGPT sign-in. ${KEYCHAIN_HELP}`,
};

/** Of teams, whose own words say what to do next. */
for (const code of `ACCOUNT_CHANGED NOT_IN_TEAM TEAM_BUSY TEAM_REFUSED TEAM_INVALID
  TEAM_GONE TEAM_BLOCKED TEAM_TOO_LARGE TEAM_FILE_DAMAGED TEAM_FILE_MISSING TEAM_FILE_REFUSED
  TEAM_ITEM_EXISTS TEAM_CHANGE_WAITING TEAM_UNWRITABLE STORAGE_FULL LAST_ADMIN TOO_MANY_TEAMS
  TOO_MANY_INVITES TOO_MANY_ITEMS ALREADY_MEMBER INVALID_EMAIL MAIL_FAILED FILE_GONE
  FILE_CHANGED FILE_NOT_SENT ADMIN_ONLY FILES_UNAVAILABLE ITEM_GONE RIGHTS_UNCONFIRMED
  UNKNOWN_PROPOSAL TEMPLATE_HAS_VIDEO SOUND_ORIGIN SONG_DOES_NOT_FIT SONG_ON_COMPUTER
  TEAM_UNREADABLE UNKNOWN_RULE`.split(/\s+/))
  PLAIN[code] = (detail) => sentence(detail).replace(/[.]?$/, ".");
PLAIN.TEAM_OFFLINE = "Nuzky can't reach your account. Check your internet connection.";

/**
 * Text for people: a known "CODE: detail" becomes plain words with a next step, wherever it sits in
 * the message ("Export failed: CODE: …"); anything else is shown as it came.
 */
export function plainError(text: string): string {
  return text.replace(/\b([A-Z][A-Z_]{3,}): ?([\s\S]*)$/, (all, code: string, detail: string) => {
    const plain = PLAIN[code];
    return plain === undefined ? all : typeof plain === "string" ? plain : plain(detail);
  });
}
