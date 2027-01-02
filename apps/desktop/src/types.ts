export interface CustomEnvironment {
  name: string;
  /** `#rrggbb` */
  color: string;
  /** Apply the production guards. */
  protected: boolean;
}

export type Environment = "none" | "dev" | "staging" | "prod" | CustomEnvironment;

/** Interface choices besides colours. See lib/look.ts for the allowed values. */
export interface UiStyle {
  accent: string | null;
  radius: number;
  density: "compact" | "cozy" | "roomy";
  backdrop: "none" | "grid" | "dots" | "lines" | "glow" | "aurora" | "dusk";
  /** Glass: see-through side panels over a soft wallpaper. Never behind terminal text. */
  panels: "solid" | "glass";
  tabs: "flush" | "pill" | "line";
  sidebar: "left" | "right";
  uiFont: "plex" | "system" | "mono";
}
type ThemeMode = "dark" | "light";
export type AnimationLevel = "full" | "reduced" | "off";
export type CredentialMethod = "password" | "private_key" | "agent";

export interface VaultStatus {
  exists: boolean;
  unlocked: boolean;
  vaultId: string | null;
  vaultName: string | null;
  keychainEnabled: boolean;
  /** Path of a vault from an older terminal app, offered when there is no other. */
  oldVault?: string | null;
  /** Why the sync folder could not be written, right after joining a vault. */
  notWritten?: string | null;
}

export interface HostSummary {
  id: string;
  /** Goes up with every change, wherever it was made. */
  revision: number;
  label: string;
  hostname: string;
  port: number;
  username: string | null;
  groupId: string | null;
  tags: string[];
  environment: Environment;
  credentialId: string | null;
  notes: string | null;
  jumpHosts?: string[];
  osc52Clipboard?: boolean;
  confirmMultilinePaste?: boolean | null;
  shouldConfirmMultilinePaste?: boolean;
  tmuxAutoAttach?: string | null;
  preferMosh?: boolean;
  preferredTerminal?: string | null;
  startupCommand?: string | null;
  /** `socks5://host:port` or `http://host:port`. */
  proxy?: string | null;
  env?: Record<string, string>;
  /** An icon from the app's own list. Images the user added stay on their computer. */
  icon?: string | null;
  /** The device it is plugged into, and the port there. Only drawn in the network map. */
  uplink?: string | null;
  uplinkPort?: string | null;
  /** More ways to the same machine. Same port, same host key. */
  otherAddresses?: string[];
  /** What the server said it runs, such as `ubuntu`. */
  os?: string | null;
}

export interface HostInput {
  id?: string;
  /** Of the item as it was when the form opened. Left out for a new one. */
  revision?: number | null;
  label: string;
  hostname: string;
  port: number;
  username: string | null;
  groupId: string | null;
  tags: string[];
  environment: Environment;
  credentialId: string | null;
  notes: string | null;
  jumpHosts?: string[];
  osc52Clipboard?: boolean;
  confirmMultilinePaste?: boolean | null;
  tmuxAutoAttach?: string | null;
  preferMosh?: boolean;
  preferredTerminal?: string | null;
  startupCommand?: string | null;
  /** `socks5://host:port` or `http://host:port`. */
  proxy?: string | null;
  env?: Record<string, string>;
  icon?: string | null;
  /** The device it is plugged into, and the port there. Only drawn in the network map. */
  uplink?: string | null;
  uplinkPort?: string | null;
  /** More ways to the same machine. Same port, same host key. */
  otherAddresses?: string[];
}

/** A device at the other end of a cable, as it introduced itself. */
export interface Neighbour {
  name: string;
  addresses: string[];
  port: string | null;
  interface: string;
  /** It passes on what others send, like a switch or a router. */
  forwards: boolean;
  /** The host in the vault that this seems to be. */
  hostId: string | null;
}

/** A server in a copied message. The password itself stays in the backend. */
export interface FoundServer {
  hostname: string;
  port: number;
  username: string | null;
  hasPassword: boolean;
  /** Label of a host with this address. */
  known: string | null;
}

/** The vaults on this computer. `null` is the usual one. */
export interface VaultChoice {
  current: string | null;
  names: string[];
  /** The ones that an Acorn has open now. */
  open: (string | null)[];
}

export interface TakenServer {
  index: number;
  label: string;
  username: string | null;
  keepPassword: boolean;
}

export interface GroupSummary {
  id: string;
  revision: number;
  label: string;
  parentId: string | null;
  /** These three are for hosts in the group that don't have their own. */
  username: string | null;
  credentialId: string | null;
  jumpHosts: string[];
}

export interface GroupInput {
  id?: string;
  revision?: number | null;
  label: string;
  username: string | null;
  credentialId: string | null;
  jumpHosts: string[];
}

/** Non-secret credential metadata returned to the UI. Secrets never cross IPC. */
export interface CredentialSummary {
  id: string;
  revision: number;
  label: string;
  username: string | null;
  method: CredentialMethod;
}

export type NewCredentialInput =
  | {
      label: string;
      username: string | null;
      method: "password";
      password: string;
    }
  | {
      label: string;
      username: string | null;
      method: "private_key";
      privateKey: string;
      passphrase: string | null;
      /** Text of the `*-cert.pub` that belongs to the key. */
      certificate?: string | null;
    }
  | {
      label: string;
      username: string | null;
      method: "agent";
    };

export interface KnownHostSummary {
  id: string;
  pattern: string;
  port: number;
  algorithm: string;
  fingerprint: string;
  marker: "trusted" | "cert_authority" | "revoked";
}

export type HostKeyIssue =
  | {
      kind: "unknown";
      hostname: string;
      port: number;
      algorithm: string;
      fingerprint: string;
      publicKey: string;
    }
  | {
      kind: "mismatch";
      hostname: string;
      port: number;
      algorithm: string;
      knownFingerprints: string[];
      presentedFingerprint: string;
    }
  | {
      kind: "revoked";
      hostname: string;
      port: number;
      fingerprint: string;
    };

/** How a connection to a server is protected, in the names SSH uses. */
export interface Safety {
  keyExchange: string;
  quantumSafe: boolean;
  cipher: string;
  hostKey: string;
  /** Nobody in between can drop the first messages unnoticed. */
  strict: boolean;
}

export type ConnectResult =
  | {
      status: "connected";
      sessionId: string;
      hostFingerprint: string;
      safety?: Safety;
      /** Null unless the user asked to save the password they typed. */
      credentialSaved?: boolean | null;
      /** The terminal runs over Mosh. */
      mosh?: boolean;
      /** Something the user should know, such as why Mosh wasn't used. */
      notice?: string;
    }
  | {
      status: "cancelled";
    }
  | {
      status: "host_key_issue";
      issue: HostKeyIssue;
    }
  | {
      status: "error";
      message: string;
      /** The jump host on the way that failed, or how many there are for the server itself. All
       * before it had answered. Missing if that isn't known. */
      failedStop?: number;
      /** Trying again changes nothing until the user does something. */
      needsUser?: boolean;
    };

export interface AuthPrompt {
  promptId: string;
  hostname: string;
  port: number;
  username: string;
  isJumpHost: boolean;
  kind: "password" | "keyboard_interactive";
  title: string;
  instructions: string;
  fields: { label: string; echo: boolean }[];
  attempt: number;
  canSave: boolean;
}

export interface ShownKey {
  algorithm: string;
  fingerprint: string;
}

export type TerminalEvent =
  | { type: "auth_prompt"; prompt: AuthPrompt }
  /** Something was finished on the way from a password to a key. */
  | { type: "step"; step: "installed" | "proven" }
  /** The server proved that it has these keys too, or no longer has some that are saved. */
  | {
      type: "host_keys_announced";
      id: string;
      hostname: string;
      new: ShownKey[];
      gone: ShownKey[];
    }
  /** The server still has a key that was revoked. */
  | { type: "host_key_revoked"; hostname: string; fingerprint: string }
  | { type: "data"; bytes: Uint8Array }
  /** Sent by the app itself, before the first output of a session that replaced a lost one. */
  | { type: "reconnected" }
  | { type: "exit"; code: number }
  /** `lost`: the connection dropped, rather than the shell ending by itself. */
  | { type: "closed"; reason: string; lost?: boolean };

/** A device in a private network such as Tailscale. */
interface NetworkDevice {
  network: string;
  name: string;
  address: string;
  os: string | null;
  online: boolean;
  /** A saved host already points at it. */
  known: boolean;
}

export interface NetworkDevices {
  networks: string[];
  devices: NetworkDevice[];
  problems: string[];
}

export interface ImportReport {
  hostsImported: number;
  knownHostsImported: number;
  warnings: string[];
  /** Key files the hosts use, by path. They are only read by `importKeyFiles`. */
  keyFiles?: { path: string; hostCount: number }[];
}

/** What a file from PuTTY, MobaXterm or a table holds. Passwords in it never get this far. */
export interface OtherApp {
  source: string;
  hosts: { name: string; address: string; port: number; username?: string | null }[];
  alreadyThere: number;
  skipped: string[];
  secretsIgnored: number;
}

export interface KeyImport {
  keysImported: number;
  skipped: string[];
}

export interface RgbColor {
  r: number;
  g: number;
  b: number;
}

export interface TerminalTheme {
  name: string;
  foreground: RgbColor;
  background: RgbColor;
  cursor: RgbColor;
  selection_background: RgbColor;
  ansi: RgbColor[];
}

export interface UiTheme {
  is_dark: boolean;
  background: RgbColor;
  surface: RgbColor;
  surface_elevated: RgbColor;
  border: RgbColor;
  text: RgbColor;
  text_muted: RgbColor;
  accent: RgbColor;
  danger: RgbColor;
}

export interface ThemePreset {
  id: string;
  name: string;
  terminal: TerminalTheme;
  ui?: UiTheme;
}

export interface ContrastAudit {
  ratio: number;
  meets_aa: boolean;
  meets_aaa: boolean;
  warning: string | null;
}

/** A font family installed on this computer. */
export interface SystemFont {
  family: string;
  monospace: boolean;
}

export type CursorStyle = "block" | "bar" | "underline";

export interface TerminalSettings {
  theme: ThemeMode;
  /** Id of the applied preset, so the Appearance view can mark it as selected. */
  themeId?: string | null;
  fontFamily: string;
  fontSize: number;
  lineHeight?: number;
  letterSpacing?: number;
  cursorStyle?: CursorStyle;
  cursorBlink?: boolean;
  scrollback?: number;
  screenReaderMode?: boolean;
  customCss?: string;
  /** Only read, to move an old font file to lib/fonts.ts. */
  customFontUrl?: string;
  customFontName?: string;
  /** A font list for the interface. Empty: the one from the look. */
  uiFontFamily?: string;
  fontWeight?: number;
  /** Space around the terminal's text, in px. */
  padding?: number;
  /** Lighten or darken text until it stands out this much. 1 leaves the theme alone. */
  minimumContrast?: number;
  /** Draw terminals with the graphics chip. Unset: where there is one. */
  gpuDrawing?: boolean;
  /** Fade the panels that don't have the keyboard. */
  dimPanels?: boolean;
  /** How long motion takes, 1 being normal. */
  motionSpeed?: number;
  animationLevel?: AnimationLevel;
  /** Draw a short trail when the terminal's cursor jumps. */
  cursorTrail?: boolean;
  /** Show how a command probably goes on. */
  suggestions?: boolean;
  /** Show pictures that programs draw in the terminal. */
  pictures?: boolean;
  /** Draw typing before a slow server has answered. */
  quickEcho?: boolean;
  /** Say when a long command ended in a session nobody watches. */
  tellWhenDone?: boolean;
  /** Ask before a destructive command runs on a protected host. */
  guardCommands?: boolean;
  /** Size of the interface, 1 being normal. The terminal has its own font size. */
  uiScale?: number;
  mascotUrl?: string;
  terminalTheme?: TerminalTheme | null;
  uiTheme?: UiTheme | null;
  style?: UiStyle;
  /** Try again by itself when a connection drops. */
  autoReconnect?: boolean;
}

/** Mirrors `core-domain::Extension`. The core checks it before the UI ever sees one. */
export interface ExtensionAction {
  title: string;
  command: string;
  run?: "background" | "terminal";
  confirm?: boolean;
  inputs?: ExtensionInput[];
}
/** Asked for before an action runs. */
interface ExtensionInput {
  name: string;
  label: string;
  default?: string;
}
export interface ExtensionView {
  title: string;
  command: string;
  columns?: string[];
  /** Paths into JSON output, one per column. */
  json?: string[];
  actions?: ExtensionAction[];
  /** Seconds between automatic refreshes. */
  refresh?: number;
  status?: { column: string; good?: string[]; warn?: string[]; bad?: string[] };
  /** The column to draw as a bar. */
  meter?: string;
}
export interface Extension {
  format: string;
  id: string;
  name: string;
  author: string;
  description: string;
  views?: ExtensionView[];
  actions?: ExtensionAction[];
}
export interface ExtensionOutput {
  rows: string[][];
  text: string;
  error: string | null;
}

export interface SnippetSummary {
  id: string;
  /** Goes up with every change, wherever it was made. */
  revision: number;
  label: string;
  command: string;
  description: string | null;
  tags: string[];
  autoExecute: boolean;
  placeholders: string[];
}

export interface SnippetInput {
  id?: string;
  /** Of the item as it was when the form opened. Left out for a new one. */
  revision?: number | null;
  label: string;
  command: string;
  description: string | null;
  tags: string[];
  autoExecute: boolean;
}

export interface TunnelSummary {
  id: string;
  /** Goes up with every change, wherever it was made. */
  revision: number;
  label: string;
  hostId: string;
  summary: string;
  autoStart: boolean;
}

export interface TunnelInput {
  id?: string;
  /** Of the item as it was when the form opened. Left out for a new one. */
  revision?: number | null;
  label: string;
  hostId: string;
  mode: "local" | "remote" | "dynamic";
  bindHost: string;
  bindPort: number;
  targetHost?: string;
  targetPort?: number;
  autoStart: boolean;
}

export interface CommandResult {
  output: string;
  errors: string;
  status: number | null;
}

/** A server's file that was changed on this computer and never sent back. */
export interface UnsentCopy {
  id: string;
  name: string;
  path: string;
  /** Seconds since 1970. */
  changedAt: number;
}

/** What happens to a server's file while it is open in the editor of this computer. */
export type EditEvent =
  | { type: "saved" }
  | { type: "conflict" }
  | { type: "failed"; message: string }
  /** `copy` is the file on this computer, when the server lacks something that was saved there. */
  | { type: "ended"; copy: string | null };

export interface ActiveTunnel {
  tunnelId: string;
  sessionId?: string;
  boundAddr: string | null;
  remoteBoundPort: number | null;
  activeConnections: number;
  totalConnections: number;
  bytesTx: number;
  bytesRx: number;
}

export interface RemoteEntry {
  name: string;
  path: string;
  kind?: "file" | "directory" | "symlink" | "other";
  is_dir: boolean;
  size: number;
  permissions: number | null;
  modified_at?: number | null;
}

export interface TransferJob {
  id: string;
  direction: "upload" | "download" | "between";
  local_path: string;
  remote_path: string;
  bytes_transferred: number;
  total_bytes: number | null;
  state: {
    state: "queued" | "running" | "completed" | "cancelled" | "failed";
    message?: string;
  };
}

export interface DetectedBackend {
  id: string;
  label: string;
  /** What opening a second server does there. */
  note: string;
  available: boolean;
}

export interface HealthFinding {
  severity: "critical" | "warning" | "info";
  message: string;
  /** What sort of finding it is, for those that the page can do something about. */
  kind?: string;
  /** The host or credential it is about. */
  item_id?: string;
  /** What it is about, and what to do. */
  item_label?: string;
  remediation?: string;
}

/** How switching a host from its password to a key ended. */
export type ToKeyResult =
  | { status: "switched" | "host_key" | "cancelled" }
  | { status: "not_proven"; writableByOthers: boolean }
  | { status: "not_installed" | "failed"; message: string };

export interface AgentStatus {
  running: boolean;
  socketPath: string | null;
  loadedKeys: number;
}

export interface SyncResult {
  /** So many items here would have gone that nothing was synced until the user says yes. */
  wouldDelete?: number | null;
  /** Why the server can't be signed in to until the user does something. Nothing was synced. */
  refused?: string | null;
  /** The folder went back to an earlier state. Nothing was synced; the user has to decide. */
  older: boolean;
  sent: number;
  received: number;
  conflicts: number;
  /** Files in the folder that aren't Acorn's or failed their check. */
  ignoredFiles: number;
  /** The damaged ones among them, by name. */
  damagedFiles: string[];
  /** Set on another computer, and valid here from now on. */
  passwordChanged: boolean;
  recoveryChanged: boolean;
  /** Why the folder could not be written, when a new password came from it all the same. */
  notWritten: string | null;
}

/** A computer that syncs this vault. */
export interface SyncComputer {
  name: string | null;
  /** By its own clock. */
  wroteAt: number | null;
  isThis: boolean;
}

/** What bringing back a backup did. */
export interface Restore {
  restored: number;
  unchanged: number;
  /** Changed here after the backup: both versions are kept. */
  newerHere: number;
}

/** A vault another computer put in a sync folder. */
export interface FolderVault {
  id: string;
  name: string;
}

/** What a server says to a computer that has no vault yet. */
export type ServerLook =
  | { kind: "unknownKey"; host: string; algorithm: string; fingerprint: string }
  | { kind: "vaults"; vaults: FolderVault[] };

/** How to sign in to a server from a computer that has no vault yet. */
export interface ServerSignIn {
  /** `user@address`, with `:port` if it isn't 22. */
  address: string;
  password: string | null;
  folder: string;
  /** The fingerprint the user has said yes to. */
  trusted: string | null;
}

export function rgbToHex(c: RgbColor): string {
  const hex = (n: number) =>
    Math.max(0, Math.min(255, Math.round(n)))
      .toString(16)
      .padStart(2, "0");
  return `#${hex(c.r)}${hex(c.g)}${hex(c.b)}`;
}

/** `never`: this build has no key to check an update with. */
export type UpdateWay = "itself" | "by_hand" | "never";

/** In bytes. The server may not say how many there are. */
export interface UpdateProgress {
  done: number;
  total: number | null;
}

/** What ends when Acorn starts again. */
export interface UpdateCloses {
  sessions: number;
  tunnels: number;
  /** Acorn is open a second time, with this vault or another. */
  /** Null if that can't be found out. */
  otherWindows: boolean | null;
}
