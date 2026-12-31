// Typed wrappers around the Tauri commands in src-tauri/src/lib.rs.
import { invoke } from "@tauri-apps/api/core";
import { listen, UnlistenFn } from "@tauri-apps/api/event";

export interface Settings {
  library_root: string;
  device_root: string;
  winamp_dir: string;
  winamp_export: boolean;
  extra_playlist_dir: string;
  delete_removed: boolean;
  verify_hash: boolean;
  rebuild_database: boolean;
  art_enabled: boolean;
  art_max_size: number;
  transcode: CopyFormat;
  sync_ratings: boolean;
  batch_gb: number;
  /** Show the iPod pages (Device, Sync, Themes). */
  ipod: boolean;
  /** The first-run welcome has been shown. */
  welcomed: boolean;
  /** Watch the library folder for new CD rips. */
  rip_watch: boolean;
  /** Where songs replaced by a CD rip go ("" = next to the library). */
  set_aside_dir: string;
  /** Close cloud backup apps while an album is being fixed. */
  pause_cloud: boolean;
  /** Share ratings, plays and song details with the phone app through the library folder (Google Drive). */
  share_with_phone?: boolean;
  /** The CD drive's read offset correction in samples (null = not set). */
  cd_offset: number | null;
  /** Fix good rips that replace nothing without asking first. */
  rip_auto_fix: boolean;
}

export interface StatsReport {
  restored: number;
  ratings_to_ipod: number;
  ratings_to_pc: number;
  conflicts: number;
  plays_shared: number;
  notes: string[];
}

export interface DeviceInfo {
  root: string;
  target: string | null;
  version: string | null;
  total_bytes: number;
  free_bytes: number;
  tagcache_files: number;
  /** Which iPod this is and how eSync syncs it (absent on older builds). */
  model?: IpodIdentity | null;
}

export type IpodSyncKind = "rockbox" | "needs_rockbox" | "shuffle" | "unsupported";

export interface IpodIdentity {
  family: string | null;
  name: string;
  capacity_gb: number;
  model_number: string | null;
  sync: IpodSyncKind;
  note: string;
}

export interface ShufflePreview {
  songs: number;
  kept: number;
  copy: number;
  convert: number;
  remove: number;
  left_out: number;
  others: number;
  bytes: number;
  capacity: number;
}

export type Action =
  | { kind: "copy"; src: string; dst: string; size: number; encode?: CopyFormat }
  | { kind: "replace"; src: string; dst: string; size: number; reason: "source_changed" | "device_changed" | "format_changed"; encode?: CopyFormat; old_size: number; replaces?: string }
  | { kind: "move"; src: string; from: string; to: string; variant: string }
  | { kind: "adopt"; src: string; dst: string }
  | { kind: "delete"; src: string; dst: string; size: number };

export type Warning =
  | { kind: "too_large"; src: string; size: number }
  | { kind: "path_too_long"; src: string; dst: string };

export interface Plan {
  actions: Action[];
  warnings: Warning[];
  unmanaged: string[];
  bytes_to_write: number;
  bytes_to_free: number;
  unchanged: number;
  /// Most extra space the sync needs at any moment.
  peak_bytes: number;
  /// Set when the sync removes an unusual number of files; must be confirmed.
  confirm_deletes: number | null;
}

export interface PlanSummary {
  copy: number;
  replace: number;
  moves: number;
  adopt: number;
  delete: number;
  unchanged: number;
  warnings: number;
  unmanaged: number;
}

export interface PlaylistReport {
  name: string;
  added_to_pc: string[];
  removed_from_pc: string[];
  added_to_device: string[];
  removed_from_device: string[];
  missing_on_device: string[];
  outside_library: string[];
  unmatched_on_device: string[];
  pc_written: boolean;
  device_written: boolean;
}

export interface Preview {
  summary: PlanSummary;
  plan: Plan;
  playlists: PlaylistReport[];
  free_bytes: number;
  /// Free space needed at the sync's peak, with a safety margin.
  needed_bytes: number;
  library_files: number;
}

export type ProgressEvent =
  | { event: "started"; actions: number; bytes: number }
  | { event: "encoding"; done: number; total: number }
  | { event: "action_started"; index: number; action: Action }
  | { event: "bytes"; done: number; total: number }
  | { event: "action_failed"; index: number; error: string }
  | { event: "finished"; report: { done: number; failed: [string, string][]; bytes_written: number; cancelled: boolean } };

export type JobEvent =
  | { stage: "files"; event: ProgressEvent }
  | { stage: "playlists"; reports: PlaylistReport[] }
  | { stage: "art"; report: { written: number; unchanged: number; missing: string[]; failed: [string, string][] } }
  | { stage: "stats"; report: StatsReport }
  | { stage: "database_update"; removed: number; carried: number; note: string | null }
  | { stage: "dj"; step: "writing" | "voicing"; done: number; total: number }
  | { stage: "done" }
  | { stage: "failed"; error: string };

export interface ThemeView {
  name: string;
  package: string;
  issues: { severity: "error" | "warning"; message: string }[];
  valid: boolean;
  builtin: boolean;
  preview: string | null;
  preview_menu: string | null;
  active: boolean;
}

export interface FirmwareBackup {
  dir: string;
  created: number;
  version: string | null;
  build_name: string | null;
  replaced_by: string | null;
}

export interface FirmwareStatus {
  installed: {
    version: string | null;
    target: string | null;
    build: string | null;
    build_name: string | null;
    build_description: string | null;
    binary_ok: boolean;
    warnings: string[];
    backups: FirmwareBackup[];
  };
  usb: { id: string; description: string; disk_mode: boolean }[];
  available: FirmwarePackage[];
  download_error: string | null;
  builds: { id: string; name: string; description: string }[];
}

export interface FirmwarePackage {
  path: string;
  kind: "zip" | "binary";
  version: string | null;
  build: string | null;
  build_name: string | null;
  files: number;
  bytes: number;
  notes: string[];
}

/** How songs are stored on an iPod (lossless files are converted; lossy ones are copied). */
export type CopyFormat =
  | "off" | "flac_cd"
  | "mp3_320" | "mp3" | "mp3_v2" | "mp3_v5" | "mp3_v7"
  | "aac_256" | "aac_192" | "aac_128"
  | "opus" | "opus_128" | "opus_96" | "opus_64";

/** One iPod's own choices, kept with that iPod. */
export interface IpodOptions {
  /** null = the default format from Settings. */
  format: CopyFormat | null;
  /** Library folders (or files) to sync; null = the whole library. */
  folders: string[] | null;
  /** Someone else's iPod: its ratings, plays and Liked songs stay on it. */
  separate: boolean;
}

export interface Track {
  rel: string;
  title: string;
  artist: string;
  album: string;
  album_artist: string;
  genre: string;
  year: number | null;
  track: number | null;
  disc: number | null;
  duration_ms: number;
  sample_rate: number;
  bits: number;
  channels: number;
  codec: string;
  added: number;
  size: number;
  mtime: number;
  rating: number;
}

/** The iPod on an Android phone's USB port (phone_ipod.rs). */
export type PhoneIpodPhase = "unplugged" | "checking" | "allow" | "unreadable" | "stuck" | "ready";

export interface PhoneIpodDone {
  report: {
    copied: number;
    already: number;
    bytes: number;
    failed: [string, string][];
    playlists: number;
    cancelled: boolean;
    stopped: string | null;
  };
  auto_database: boolean;
}

export interface PhoneIpodProgress {
  done: number;
  total: number;
  current: string;
  bytes: number;
}

export interface PhoneIpodState {
  phase: PhoneIpodPhase;
  target: string | null;
  free_bytes: number | null;
  error: string;
  running: boolean;
  progress: PhoneIpodProgress | null;
  last: PhoneIpodDone | null;
}

export interface DjPick {
  rel: string;
  /** Why the DJ picked it, e.g. "Deep cut · Your #3 artist · Played twice". */
  why: string;
}

export type DjStationId = "deep_cuts" | "rediscover" | "heavy_rotation" | "forgotten_favorites" | "fresh_arrivals";

export interface DjStation {
  id: DjStationId;
  name: string;
  blurb: string;
  picks: DjPick[];
}

export interface DjSet {
  kind: string;
  title: string;
  /** What the DJ says before the set. */
  intro: string;
  /** The reason for the set, in plain words. */
  why: string;
  picks: DjPick[];
  /** What the set was about, so later shows give it a rest. */
  theme?: string;
  /** Which written intro was used. */
  line?: string;
}

export interface DjShow {
  seed: number;
  opener: string;
  sets: DjSet[];
  duration_ms: number;
  /** About a show you asked for ("That's everything that fits: 40 minutes."). */
  note?: string;
}

export interface DjHeldBack {
  rel: string;
  status: "banned" | "benched" | "resting";
  why: string;
}

export interface DjRelease {
  artist_key: string;
  artist: string;
  title: string;
  kind: string;
  day: number;
  /** "this Friday", "on January 9". */
  when: string;
  out: boolean;
}

export interface DjHeadline {
  title: string;
  link: string;
  source: string;
  at: number;
  artists: string[];
}

export interface DjNews {
  releases: DjRelease[];
  headlines: DjHeadline[];
  refreshing: boolean;
  enabled: boolean;
}

/** How far the DJ is with listening: first the plain measurements, then how songs feel. */
export interface AnalysisStatus { done: number; total: number; running: boolean; enabled: boolean; heard: number; to_hear: number; can_get_ear: boolean; problem: string | null }

/** A kind of music of the listener's own, shown by a few artists. */
export interface Lane { name: string; artists: string[]; say: string }
export interface Taste { at: number; lanes: Lane[]; avoid: string[] }

export interface DjSettings {
  sync_stations: boolean;
  station_length: number;
  sync_show: boolean;
  show_minutes: number;
  /** How many shows to put on the iPod at each sync (1-5). */
  ipod_shows: number;
  voice_enabled: boolean;
  voice: string;
  ai_intros: boolean;
  /** 0 = as recorded, 1 = a little deeper, 2 = deeper and slower. */
  voice_depth: number;
  /** Heavier British accent: 0, 0.5, 1 or 1.5 (British voices only). */
  voice_accent: number;
  /** How the DJ says names: [name, sounds like]. Adds to or replaces the built-in list. */
  names: [string, string][];
  /** Look up new albums and music news about your artists. */
  news_enabled: boolean;
  /** Listen to each song once, in the background, for mood sets. */
  analyze_enabled: boolean;
  /** How the studio voice sounds, in words. */
  studio_description: string;
  /** Android: use the phone's built-in voice even when Fenrir's is downloaded. */
  phone_own_voice: boolean;
  /** The listener's star sign ("scorpio"), for a daily sign set; "" = off. */
  star_sign: string;
}

export interface VoiceStatus {
  parts: { id: string; label: string; size: number; installed: boolean }[];
  voice_ready: boolean;
  words_ready: boolean;
  /** The studio voice's downloads (empty where it can't run). */
  studio_parts: { id: string; label: string; size: number; installed: boolean }[];
  studio_available: boolean;
  studio_ready: boolean;
  setup_running: boolean;
  /** [id, label] */
  voices: [string, string][];
  /** Android: the classic DJ voice on the phone. `cannot` says why it can't run here ("" when it can). */
  phone?: { cannot: string; size: number; installed: boolean; failed: boolean };
}

export type VoiceSetupEvent =
  | { kind: "progress"; part: string; label: string; done: number; total: number }
  | { kind: "unpacking"; part: string; label: string }
  | { kind: "done" }
  | { kind: "failed"; error: string };

export type TagField = "title" | "artist" | "album" | "album_artist" | "genre" | "year" | "track" | "disc";
export type TagEdit = Partial<Record<TagField, string>>;

export interface TagChange {
  rel: string;
  field: TagField;
  old: string;
  new: string;
}

export interface EditResult {
  batch: number | null;
  written: number;
  skipped: [string, string][];
  changed: Track[];
}

export type SmartField = "title" | "artist" | "album" | "album_artist" | "genre" | "year" | "rating" | "plays" | "last_played" | "added" | "duration" | "format" | "sample_rate" | "bits" | "folder";
export type SmartOp = "is" | "is_not" | "contains" | "not_contains" | "starts_with" | "gt" | "lt" | "between" | "in_last" | "not_in_last";
export type LimitBy = "random" | "most_played" | "least_played" | "highest_rated" | "lowest_rated" | "recently_added" | "least_recently_added" | "recently_played" | "least_recently_played" | "album" | "artist" | "title";

export interface SmartRule {
  field: SmartField;
  op: SmartOp;
  value: string;
  value2: string;
}

export interface SmartDef {
  id: string;
  name: string;
  match_all: boolean;
  rules: SmartRule[];
  limit: { count: number; unit: "songs" | "minutes" | "hours" | "gb"; by: LimitBy } | null;
  sync: boolean;
}

export interface SmartView extends SmartDef {
  songs: number;
}

export interface FileMove {
  from: string;
  to: string;
}

export interface MoveResult {
  batch: number | null;
  moved: number;
  skipped: [string, string][];
  tracks: Track[];
}

export type OrderSource = "tags" | "playlist" | "device" | "file_names" | "manual" | "unknown";

export interface SongFix {
  rel: string;
  title: string;
  old_track: number | null;
  new_track: number | null;
  old_disc: number | null;
  new_disc: number | null;
  to: string | null;
}

export type RipVerdict = "verified" | "clean" | "problems" | "incomplete";

/** A good rip eSync fixed on its own. */
export interface RipFixed {
  folder: string;
  artist: string;
  album: string;
  renamed: number;
  retagged: number;
  cover: boolean;
  paused: string[];
  skipped: number;
}

export interface PendingRip {
  folder: string;
  artist: string;
  album: string;
  verdict: RipVerdict | null;
}

export interface CdDrive {
  path: string;
  label: string;
  has_audio_cd: boolean;
}

export interface CdTrackInfo {
  number: number;
  title: string;
  artist: string;
  length_ms: number | null;
}

export interface CdRelease {
  mbid: string;
  title: string;
  artist: string;
  date: string;
  country: string;
  label: string;
  barcode: string;
  disc: number;
  discs: number;
  tracks_before: number;
  tracks: CdTrackInfo[];
  exact: boolean;
  has_cover: boolean;
}

export interface CdLibraryMatch {
  folder: string;
  songs: number;
  ripped: boolean;
}

export interface CdDisc {
  drive: string;
  tracks: { number: number; audio: boolean; seconds: number }[];
  disc_id: string;
  seconds: number;
  releases: CdRelease[];
  lookup_error: string | null;
  in_library: CdLibraryMatch | null;
}

export interface CdOffsetGuess {
  drive_model: string;
  offset: number | null;
  source: "settings" | "log" | "";
}

export interface RipRequest {
  drive: string;
  artist: string;
  album: string;
  year: string;
  genre: string;
  mbid: string;
  disc: number;
  discs: number;
  songs: { number: number; title: string; artist: string }[];
  offset: number;
  folder: string;
}

export interface RipProgress {
  index: number;
  count: number;
  number: number;
  title: string;
  stage: "test" | "copy" | "reread" | "verify" | "save" | "check";
  fraction: number;
}

export interface RipDone {
  folder: string;
  cancelled: boolean;
  error: string | null;
  summary: string;
  verdict: RipVerdict | null;
}

export interface HealSong {
  rel: string;
  title: string;
  artist: string;
  from_cd: boolean;
  old_track: number | null;
  new_track: number;
  to: string | null;
  changes: string[];
}

export interface HealPlan {
  folder: string;
  artist: string;
  album: string;
  logs: { name: string; verdict: RipVerdict; summary: string }[];
  cd_tracks: number;
  bonus_tracks: number;
  songs: HealSong[];
  set_aside: { rel: string; title: string; replaced_by: string }[];
  tag_changes: TagChange[];
  file_fixes: Record<string, { strip_id3: boolean; total_tracks: number | null; total_discs: number | null; embed_cover: boolean }>;
  cover: { from: string; from_song: string; width: number; height: number } | null;
  playlists: string[];
  carry: [string, string][];
  warnings: string[];
  blockers: string[];
  fingerprint: string;
}

export interface HealResult {
  set_aside: number;
  retagged: number;
  renamed: number;
  cover: boolean;
  playlists: number;
  carried: number;
  set_aside_dir: string;
  paused: string[];
  skipped: [string, string][];
  tracks: Track[];
}

export interface AlbumFix {
  folder: string;
  artist: string;
  album: string;
  problems: string[];
  numbering: boolean;
  source: OrderSource;
  source_detail: string;
  songs: SongFix[];
  playlists: string[];
  fixable: boolean;
}

export interface StandardResult {
  tag_batch: number | null;
  move_batch: number | null;
  albums: number;
  retagged: number;
  renamed: number;
  playlists: string[];
  skipped: [string, string][];
  tracks: Track[];
}

export interface DupeGroup {
  songs: string[];
  same_album: boolean;
  identical: boolean;
}

export interface PlaylistInfo {
  id: string;
  name: string;
  songs: number;
}

export interface PlaylistItem {
  path: string;
  rel: string | null;
}

export interface EditBatch {
  id: number;
  at: number;
  label: string;
  files: number;
  undone: boolean;
}

export interface RefreshReport {
  total: number;
  added: number;
  updated: number;
  removed: number;
  // Songs renamed outside the app whose ratings and play counts were found again.
  followed: number;
}

export interface EqSettings {
  enabled: boolean;
  preamp: number;
  bands: number[];
}

export type Repeat = "off" | "all" | "one";

export interface PlayerSettings {
  volume: number;
  eq: EqSettings;
  replay_gain: "off" | "track" | "album";
  untagged_gain_db: number;
  exclusive: boolean;
  shuffle: boolean;
  repeat: Repeat;
  /** When songs run into each other: never, in DJ shows, or always (albums in order stay gapless). */
  crossfade: "off" | "dj" | "all";
  crossfade_secs: number;
}

export interface OutputInfo {
  device: string;
  rate: number;
  channels: number;
  exclusive: boolean;
  container_bits: number;
  valid_bits: number;
  float: boolean;
  note: string | null;
}

export interface PlayerStatus {
  state: "stopped" | "playing" | "paused";
  item_id: number | null;
  path: string | null;
  rel: string | null;
  position_ms: number;
  duration_ms: number | null;
  format: { rate: number; channels: number; bits: number } | null;
  codec: string | null;
  output: OutputInfo | null;
  bit_perfect: boolean;
  settings: PlayerSettings;
  queue_version: number;
  error: string | null;
  os_media?: boolean;
  /** The podcast episode playing, when it is one. */
  podcast?: PodcastNow | null;
}

export interface PodcastNow {
  show_id: string;
  show: string;
  guid: string;
  title: string;
}

export interface PodcastEpisode {
  guid: string;
  title: string;
  summary: string;
  /** Unix seconds it came out. */
  at: number;
  /** Length in seconds (0 when the feed doesn't say). */
  secs: number;
  downloaded: boolean;
  downloading: boolean;
  pos_ms: number;
  dur_ms: number;
  played: boolean;
}

export interface PodcastShow {
  id: string;
  title: string;
  feed: string;
  cover: string | null;
  fetched_at: number;
  error: string | null;
  episodes: PodcastEpisode[];
  builtin: boolean;
}

export interface PodcastsView {
  shows: PodcastShow[];
  auto_download: boolean;
}

export type CloudService = "google" | "dropbox" | "onedrive" | "webdav";

export interface DriveStatus {
  enabled: boolean;
  /** The cloud service in use, and its name to show. */
  service: CloudService;
  service_name: string;
  /** Services this copy of eSync can sign in to. */
  available: CloudService[];
  /** Who is signed in (email address, or user at server), when known. */
  who: string;
  /** A browser sign-in (Dropbox, OneDrive) is under way. */
  signing_in: boolean;
  sign_in_error: string | null;
  signed_in: boolean;
  folder: string;
  songs: number;
  on_phone: number;
  downloads: number;
  used_gb: number;
  cache_gb: number;
  last_sync: number;
  pc_shared: boolean;
}

export interface CloudBrowse {
  id: string;
  folders: { id: string; name: string }[];
  songs: number;
}

export interface DriveFolder {
  id: string;
  name: string;
  place: string;
  /** Folders directly inside (artists, for a music library). The list comes most likely first. */
  subfolders: number;
}

export interface SleepView {
  seconds: number | null;
  end_of_song: boolean;
}

export interface QueueItem {
  id: number;
  path: string;
  rel: string | null;
  podcast?: PodcastNow | null;
}

export interface QueueView {
  items: QueueItem[];
  current: number | null;
}

/** Where to add to the queue: at the end, after the current song, or now
 * (then back to what was playing, where it stopped). */
export type QueuePlace = "end" | "next" | "now";

export type PlayerCommand = "toggle" | "play" | "pause" | "stop" | "next" | "prev" | "clear" | "seek" | "jump" | "remove";

export const api = {
  podcasts: (refresh = false) => invoke<PodcastsView>("podcasts_list", { refresh }),
  podcastCover: (show: string) => invoke<string | null>("podcast_cover", { show }),
  podcastPlay: (show: string, guid: string) => invoke<void>("podcast_play", { show, guid }),
  /** The newest episode of each show not yet heard. Returns how many. */
  podcastPlayLatest: (place: QueuePlace = "now") => invoke<number>("podcast_play_latest", { place }),
  podcastEnqueue: (show: string, guid: string, place: QueuePlace) => invoke<void>("podcast_enqueue", { show, guid, place }),
  /** Move a show up or down ("Play the news" follows this order). */
  podcastMoveShow: (id: string, up: boolean) => invoke<void>("podcast_move_show", { id, up }),
  podcastDownload: (show: string, guid: string) => invoke<void>("podcast_download", { show, guid }),
  podcastMark: (show: string, guid: string, played: boolean) => invoke<void>("podcast_mark", { show, guid, played }),
  podcastAdd: (feed: string) => invoke<string>("podcast_add", { feed }),
  podcastRemove: (id: string) => invoke<void>("podcast_remove", { id }),
  podcastRestoreDefaults: () => invoke<void>("podcast_restore_defaults"),
  podcastSetAuto: (on: boolean) => invoke<void>("podcast_set_auto", { on }),
  onPodcasts: (cb: () => void): Promise<UnlistenFn> => listen("podcasts", () => cb()),
  getSettings: () => invoke<Settings>("get_settings"),
  getIpodOptions: () => invoke<{ options: IpodOptions; default_format: CopyFormat; total_bytes: number }>("get_ipod_options"),
  setIpodOptions: (options: IpodOptions) => invoke<void>("set_ipod_options", { options }),
  saveSettings: (settings: Settings) => invoke<void>("save_settings", { settings }),
  detectDevices: () => invoke<DeviceInfo[]>("detect_devices"),
  probeDevice: (root: string) => invoke<DeviceInfo>("probe_device", { root }),
  winampRunning: () => invoke<boolean>("winamp_running"),
  winampImport: () => invoke<{ found: boolean; ratings: number; plays: number; playlists: number; playlists_kept: number }>("winamp_import_now"),
  previewSync: () => invoke<Preview>("preview_sync"),
  runSync: (confirmDeletes: number | null) => invoke<void>("run_sync", { confirmDeletes }),
  ffmpegStatus: () => invoke<string | null>("ffmpeg_status"),
  installFfmpeg: () => invoke<string | null>("install_ffmpeg"),
  listThemes: () => invoke<ThemeView[]>("list_themes"),
  importTheme: (path: string) => invoke<string[]>("import_theme", { path }),
  activateTheme: (pkg: string, name: string) => invoke<void>("activate_theme", { package: pkg, name }),
  revertTheme: () => invoke<void>("revert_theme"),
  removeTheme: (pkg: string) => invoke<void>("remove_theme", { package: pkg }),
  appVersion: () => invoke<{ version: string; installed: boolean }>("app_version"),
  playerSleep: (minutes: number | null, endOfSong: boolean) => invoke<SleepView | null>("player_sleep", { minutes, endOfSong }),
  phoneIpodState: () => invoke<PhoneIpodState>("phone_ipod_state"),
  phoneIpodCopy: (rels: string[], playlists: { name: string; rels: string[] }[]) => invoke<void>("phone_ipod_copy", { rels, playlists }),
  phoneIpodCancel: () => invoke<void>("phone_ipod_cancel"),
  onPhoneIpodProgress: (cb: (p: PhoneIpodProgress) => void): Promise<UnlistenFn> =>
    listen<PhoneIpodProgress>("phone-ipod-progress", (e) => cb(e.payload)),
  onPhoneIpodDone: (cb: (d: PhoneIpodDone) => void): Promise<UnlistenFn> =>
    listen<PhoneIpodDone>("phone-ipod-done", (e) => cb(e.payload)),
  driveStatus: () => invoke<DriveStatus>("drive_status"),
  driveSync: () => invoke<DriveStatus>("drive_sync"),
  driveFindFolders: (name: string) => invoke<DriveFolder[]>("drive_find_folders", { name }),
  /** A folder's subfolders on the cloud service (null = the top). */
  cloudBrowse: (id: string | null) => invoke<CloudBrowse>("cloud_browse", { id }),
  /** Switch to a service; Dropbox and OneDrive return their sign-in page to open. */
  cloudSignIn: (service: CloudService) => invoke<string | null>("cloud_sign_in", { service }),
  cloudWebdav: (url: string, user: string, password: string) => invoke<void>("cloud_webdav", { url, user, password }),
  cloudSignOut: () => invoke<void>("cloud_sign_out"),
  driveUseFolder: (id: string | null, name: string | null) => invoke<void>("drive_use_folder", { id, name }),
  driveSetCache: (gb: number) => invoke<void>("drive_set_cache", { gb }),
  /** keep = true: keep these songs on the phone; false: let them go. Returns how many are waiting to download. */
  driveDownload: (rels: string[], keep: boolean) => invoke<number>("drive_download", { rels, keep }),
  driveOnPhone: () => invoke<{ on_phone: string[]; downloads: string[] }>("drive_on_phone"),
  onDriveProgress: (cb: (p: { done: number; total: number; error: string | null }) => void): Promise<UnlistenFn> =>
    listen("drive-progress", (e) => cb(e.payload as { done: number; total: number; error: string | null })),
  onDriveSync: (cb: (p: { songs: number; step: string }) => void): Promise<UnlistenFn> =>
    listen("drive-sync", (e) => cb(e.payload as { songs: number; step: string })),
  playerSleepStatus: () => invoke<SleepView | null>("player_sleep_status"),
  checkForUpdate: () => invoke<{ version: string; notes: string | null; date: string | null; url?: string } | null>("check_for_update"),
  installUpdate: () => invoke<void>("install_update"),
  onUpdateProgress: (cb: (p: { done: number; total: number | null }) => void): Promise<UnlistenFn> =>
    listen<{ done: number; total: number | null }>("update-progress", (e) => cb(e.payload)),
  firmwareStatus: () => invoke<FirmwareStatus>("firmware_status"),
  inspectFirmware: (path: string) => invoke<FirmwarePackage>("inspect_firmware", { path }),
  installFirmware: (path: string) => invoke<{ version: string | null; build_name: string | null; files_written: number; backup: string }>("install_firmware", { path }),
  restoreFirmware: (backup: string) => invoke<void>("restore_firmware", { backup }),
  ejectDevice: () => invoke<void>("eject_device"),
  cancelSync: () => invoke<void>("cancel_sync"),
  shufflePreview: (rels: string[]) => invoke<ShufflePreview>("shuffle_preview", { rels }),
  shuffleFill: (rels: string[]) => invoke<ShufflePreview>("shuffle_fill", { rels }),
  onShuffleProgress: (cb: (p: { done: number; total: number; song: string }) => void): Promise<UnlistenFn> =>
    listen<{ done: number; total: number; song: string }>("shuffle-progress", (e) => cb(e.payload)),
  rebuildDatabase: () => invoke<number>("rebuild_database"),
  applyRockboxSettings: () => invoke<string | null>("apply_rockbox_settings"),
  installLikeButton: () => invoke<string>("install_like_button"),
  libraryLoad: () => invoke<Track[]>("library_load"),
  libraryRefresh: () => invoke<{ tracks: Track[]; report: RefreshReport }>("library_refresh"),
  onLibraryProgress: (cb: (p: { done: number; total: number }) => void): Promise<UnlistenFn> =>
    listen<{ done: number; total: number }>("library-progress", (e) => cb(e.payload)),
  setRating: (rels: string[], stars: number) => invoke<boolean>("set_rating", { rels, stars }),
  tagsPreview: (rels: string[], edit: TagEdit) => invoke<TagChange[]>("tags_preview", { rels, edit }),
  tagsApply: (rels: string[], edit: TagEdit) => invoke<EditResult>("tags_apply", { rels, edit }),
  tagsHistory: () => invoke<EditBatch[]>("tags_history"),
  tagsUndo: (batch: number) => invoke<EditResult>("tags_undo", { batch }),
  libraryMissingArt: () => invoke<string[]>("library_missing_art"),
  playlistsList: () => invoke<PlaylistInfo[]>("playlists_list"),
  playlistItems: (id: string) => invoke<PlaylistItem[]>("playlist_items", { id }),
  playlistSave: (id: string, paths: string[]) => invoke<void>("playlist_save", { id, paths }),
  playlistAdd: (id: string, rels: string[]) => invoke<number>("playlist_add", { id, rels }),
  playlistCreate: (name: string, rels: string[]) => invoke<PlaylistInfo>("playlist_create", { name, rels }),
  playlistRename: (id: string, name: string) => invoke<string>("playlist_rename", { id, name }),
  playlistDelete: (id: string) => invoke<void>("playlist_delete", { id }),
  djSettings: () => invoke<DjSettings>("dj_settings"),
  djSaveSettings: (settings: DjSettings) => invoke<void>("dj_save_settings", { settings }),
  djStations: (length?: number) => invoke<DjStation[]>("dj_stations", { length: length ?? null }),
  djNews: () => invoke<DjNews>("dj_news"),
  djAnalysisStatus: () => invoke<AnalysisStatus>("dj_analysis_status"),
  djTaste: () => invoke<{ taste: Taste; avoidable: [string, string][] }>("dj_taste"),
  djSetTaste: (taste: Taste) => invoke<Taste>("dj_set_taste", { taste }),
  djHear: () => invoke<void>("dj_hear"),
  djAnalysisStart: () => invoke<void>("dj_analysis_start"),
  onDjAnalysis: (cb: () => void): Promise<UnlistenFn> => listen("dj-analysis", () => cb()),
  onDjNews: (cb: () => void): Promise<UnlistenFn> => listen("dj-news", () => cb()),
  djShow: (minutes?: number) => invoke<DjShow>("dj_show", { minutes: minutes ?? null, seedValue: null }),
  djHeldBack: () => invoke<DjHeldBack[]>("dj_held_back"),
  djBan: (rels: string[], banned: boolean) => invoke<void>("dj_ban", { rels, banned }),
  /** A show made to a request in plain words. */
  djAsk: (text: string) => invoke<DjShow>("dj_ask", { text }),
  djWriteIntros: (show: DjShow) => invoke<DjShow>("dj_write_intros", { show }),
  djPlayShow: (show: DjShow) => invoke<void>("dj_play_show", { show }),
  /** Whether a DJ show is playing (shuffle and repeat are off until it ends). */
  djMode: () => invoke<boolean>("dj_mode"),
  /** End the DJ: shuffle and repeat go back to what they were. */
  djEnd: () => invoke<void>("dj_end"),
  onDjMode: (cb: (on: boolean) => void): Promise<UnlistenFn> => listen<boolean>("dj-mode", (e) => cb(e.payload)),
  /** Songs played lately ([rel, when]) and rated 4-5 stars lately ([rel, stars, when]). */
  homeFeed: () => invoke<{ recent: [string, number][]; rated: [string, number, number][] }>("home_feed"),
  /** Phone: the PC's newest recorded show (spoken in the DJ's own voice) not yet played. */
  djPcShow: () => invoke<{ made: number; voice: string; show: DjShow } | null>("dj_pc_show"),
  voiceStatus: () => invoke<VoiceStatus>("voice_status"),
  /** Android: take Fenrir's voice off the phone again. */
  voiceRemovePhone: () => invoke<void>("voice_remove_phone"),
  voiceSetup: (which?: "studio") => invoke<void>("voice_setup", { which: which ?? null }),
  voiceCancelSetup: () => invoke<void>("voice_cancel_setup"),
  voiceSample: (voice: string, depth: number, accent: number) => invoke<void>("voice_sample", { voice, depth, accent }),
  voiceBuiltinNames: () => invoke<[string, string][]>("voice_builtin_names"),
  voiceTryName: (name: string, sounds: string) => invoke<void>("voice_try_name", { name, sounds }),
  onVoiceSetup: (cb: (e: VoiceSetupEvent) => void): Promise<UnlistenFn> => listen<VoiceSetupEvent>("voice-setup", (e) => cb(e.payload)),
  smartList: () => invoke<SmartView[]>("smart_list"),
  smartSongs: (def: SmartDef) => invoke<string[]>("smart_songs", { def }),
  smartSave: (def: SmartDef) => invoke<SmartDef>("smart_save", { def }),
  smartDelete: (id: string) => invoke<void>("smart_delete", { id }),
  recordPlay: (rel: string) => invoke<void>("record_play", { rel }),
  /** Folders of sleep sounds: plays there don't count, and tidying skips them. */
  sleepFolders: () => invoke<string[]>("sleep_folders"),
  setSleepFolder: (folder: string, on: boolean) => invoke<string[]>("set_sleep_folder", { folder, on }),
  tidyPreview: (rels: string[]) => invoke<FileMove[]>("tidy_preview", { rels }),
  tidyApply: (rels: string[]) => invoke<MoveResult>("tidy_apply", { rels }),
  standardCheck: (rels: string[], overrides: Record<string, number> = {}) => invoke<AlbumFix[]>("standard_check", { rels, overrides }),
  standardApply: (folders: string[], overrides: Record<string, number> = {}) => invoke<StandardResult>("standard_apply", { folders, overrides }),
  cdDrives: () => invoke<CdDrive[]>("cd_drives"),
  cdRead: (drive: string) => invoke<CdDisc>("cd_read", { drive }),
  cdLibraryMatch: (artist: string, album: string) => invoke<CdLibraryMatch | null>("cd_library_match", { artist, album }),
  cdCover: (mbid: string) => invoke<string | null>("cd_cover", { mbid }),
  cdOffsetGuess: (drive: string) => invoke<CdOffsetGuess>("cd_offset_guess", { drive }),
  cdRip: (req: RipRequest) => invoke<void>("cd_rip", { req }),
  cdRipCancel: () => invoke<void>("cd_rip_cancel"),
  cdRipBusy: () => invoke<boolean>("cd_rip_busy"),
  onCdRipProgress: (cb: (p: RipProgress) => void): Promise<UnlistenFn> => listen<RipProgress>("cd-rip-progress", (e) => cb(e.payload)),
  onCdRipDone: (cb: (d: RipDone) => void): Promise<UnlistenFn> => listen<RipDone>("cd-rip-done", (e) => cb(e.payload)),
  ripCheck: (folder: string) => invoke<HealPlan>("rip_check", { folder }),
  ripApply: (folder: string, fingerprint: string) => invoke<HealResult>("rip_apply", { folder, fingerprint }),
  ripsPending: () => invoke<PendingRip[]>("rips_pending"),
  ripDismiss: (folder: string) => invoke<PendingRip[]>("rip_dismiss", { folder }),
  onRipsPending: (cb: (r: PendingRip[]) => void): Promise<UnlistenFn> => listen<PendingRip[]>("rips-pending", (e) => cb(e.payload)),
  onRipFixed: (cb: (r: RipFixed) => void): Promise<UnlistenFn> => listen<RipFixed>("rip-fixed", (e) => cb(e.payload)),
  dupesFind: () => invoke<DupeGroup[]>("dupes_find"),
  dupesSetAside: (pairs: [string, string][]) => invoke<MoveResult>("dupes_set_aside", { pairs }),
  movesHistory: () => invoke<EditBatch[]>("moves_history"),
  movesUndo: (batch: number) => invoke<MoveResult>("moves_undo", { batch }),
  playerStatus: () => invoke<PlayerStatus>("player_status"),
  trackInfo: (rel: string) => invoke<Track | null>("track_info", { rel }),
  playerQueue: () => invoke<QueueView>("player_queue"),
  onPlayerStatus: (cb: (s: PlayerStatus) => void): Promise<UnlistenFn> =>
    listen<PlayerStatus>("player-status", (e) => cb(e.payload)),
  /** Stars set outside the page (lock screen, notification, car). */
  onRatingsChanged: (cb: (r: { rels: string[]; stars: number }) => void): Promise<UnlistenFn> =>
    listen<{ rels: string[]; stars: number }>("ratings-changed", (e) => cb(e.payload)),
  onPlayerQueue: (cb: (q: QueueView) => void): Promise<UnlistenFn> =>
    listen<QueueView>("player-queue", (e) => cb(e.payload)),
  /** `start` null shuffles the songs, leaving out intros, outros, skits and silence. */
  play: (rels: string[], start: number | null) => invoke<void>("player_play", { rels, start }),
  enqueue: (rels: string[], place: QueuePlace) => invoke<void>("player_enqueue", { rels, place }),
  /** Move a queue entry between play positions. */
  playerMove: (from: number, to: number) => invoke<void>("player_move", { from, to }),
  playerCommand: (cmd: PlayerCommand, arg?: number) => invoke<void>("player_command", { cmd, arg: arg ?? null }),
  setPlayerSettings: (settings: PlayerSettings) => invoke<void>("player_set_settings", { settings }),
  trackArt: (rel: string, size?: number) => invoke<string | null>("track_art", { rel, size: size ?? null }),
  onProgress: (cb: (e: JobEvent) => void): Promise<UnlistenFn> => listen<JobEvent>("sync-progress", (e) => cb(e.payload)),
};

export function formatBytes(n: number): string {
  const units = ["B", "KB", "MB", "GB", "TB"];
  let i = 0;
  let v = Math.abs(n);
  while (v >= 1024 && i < units.length - 1) {
    v /= 1024;
    i++;
  }
  return `${n < 0 ? "-" : ""}${v.toFixed(i === 0 ? 0 : 1)} ${units[i]}`;
}

export function formatTime(ms: number): string {
  const s = Math.max(0, Math.floor(ms / 1000));
  const h = Math.floor(s / 3600);
  const m = Math.floor((s % 3600) / 60);
  const sec = String(s % 60).padStart(2, "0");
  return h > 0 ? `${h}:${String(m).padStart(2, "0")}:${sec}` : `${m}:${sec}`;
}

/** "FLAC 24/96" style label. */
export function formatQuality(codec: string | null | undefined, bits: number, rate: number): string {
  const khz = rate ? `${+(rate / 1000).toFixed(1)}` : "";
  if (!codec) return "";
  if (bits && rate) return `${codec} ${bits}/${khz}`;
  if (rate) return `${codec} ${khz} kHz`;
  return codec;
}
