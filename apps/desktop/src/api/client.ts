import { Channel, invoke } from "@tauri-apps/api/core";
import type { RecordingFile } from "../lib/recorder";
import { WriteQueue } from "../lib/writeQueue";
import type {
  ActiveTunnel,
  AgentStatus,
  CommandResult,
  ConnectResult,
  ContrastAudit,
  CredentialSummary,
  DetectedBackend,
  EditEvent,
  Extension,
  ExtensionOutput,
  FolderVault,
  FoundServer,
  GroupInput,
  GroupSummary,
  HealthFinding,
  HostInput,
  HostSummary,
  ImportReport,
  KeyImport,
  KnownHostSummary,
  Neighbour,
  NetworkDevices,
  NewCredentialInput,
  OtherApp,
  RemoteEntry,
  Restore,
  ServerLook,
  ServerSignIn,
  SnippetInput,
  SnippetSummary,
  SyncComputer,
  SyncResult,
  SystemFont,
  TakenServer,
  TerminalEvent,
  TerminalTheme,
  ThemePreset,
  ToKeyResult,
  TransferJob,
  TunnelInput,
  TunnelSummary,
  UnsentCopy,
  UpdateCloses,
  UpdateProgress,
  UpdateWay,
  VaultChoice,
  VaultStatus,
} from "../types";
import { readAudited, readPresets, themeForRust } from "./themes";

export type WantedPath = "sync_folder" | "backup" | "new_backup" | "other_app";

export interface BackendClient {
  vaultStatus(): Promise<VaultStatus>;
  createVault(
    name: string,
    masterPassword: string,
  ): Promise<{ recoveryKey: string; status: VaultStatus }>;
  unlockVault(masterPassword: string): Promise<VaultStatus>;
  unlockWithRecovery(recoveryKey: string): Promise<VaultStatus>;
  lockVault(): Promise<VaultStatus>;
  /** `current` may also be the recovery key, for somebody who forgot the password. */
  changeMasterPassword?(current: string, newPassword: string): Promise<void>;
  /** Replaces the recovery key and returns the new one, which can't be asked for again. */
  renewRecoveryKey?(masterPassword: string): Promise<string>;
  touchActivity(): Promise<void>;
  /** When the vault locks by itself. */
  setAutoLock?(minutes: number, withScreen: boolean): Promise<void>;
  /** Marks the window in the taskbar or dock until it is opened. */
  askForAttention?(): Promise<void>;

  listHosts(): Promise<HostSummary[]>;
  saveHost(input: HostInput): Promise<HostSummary>;
  /** Say what a device is plugged into. Changes nothing else about it. */
  placeHost?(
    id: string,
    revision: number,
    uplink: string | null,
    uplinkPort: string | null,
  ): Promise<HostSummary>;
  /** Host id to the address this computer uses, all of them. */
  chooseAddresses?(chosen: Record<string, string>): Promise<void>;
  /** What a connected server is plugged into, as its `lldpd` knows it. */
  neighbours?(sessionId: string): Promise<Neighbour[]>;
  deleteHost(id: string): Promise<void>;

  listGroups(): Promise<GroupSummary[]>;
  saveGroup?(input: GroupInput): Promise<GroupSummary>;
  deleteGroup?(id: string): Promise<void>;
  listCredentials(): Promise<CredentialSummary[]>;
  createCredential(input: NewCredentialInput): Promise<CredentialSummary>;

  listKnownHosts(): Promise<KnownHostSummary[]>;
  trustHostKey(hostname: string, port: number, algorithm: string, publicKey: string): Promise<void>;
  /** Yes to what a `host_keys_announced` event asked. */
  takeAnnouncedKeys(id: string): Promise<void>;
  removeKnownHost(hostname: string, port: number): Promise<void>;

  importOpenSshDefaults(): Promise<ImportReport>;
  importKeyFiles(): Promise<KeyImport>;
  /** The system's own window for choosing. `null` if it was closed without a choice. */
  choosePath?(what: WantedPath): Promise<string | null>;
  /** Files on this computer that may be exports of other SSH apps. */
  otherAppFiles?(): Promise<string[]>;
  otherAppRead?(path: string): Promise<OtherApp>;
  otherAppImport?(path: string): Promise<number>;
  /** Devices in this computer's private networks. */
  /** Servers in the copied text. `null`: here only the page can read the clipboard. */
  messageRead?(text?: string): Promise<FoundServer[] | null>;
  messageTake?(chosen: TakenServer[], clearClipboard: boolean): Promise<number>;
  /** What is left of the last crash, or null. It stays on this computer. */
  crashNote?(): Promise<string | null>;
  crashNoteForget?(): Promise<void>;
  /** How this Acorn gets its next version. */
  updateWay?(): Promise<UpdateWay>;
  /** Asks GitHub for a newer version, or null. Only when the user asks. */
  updateLook?(): Promise<string | null>;
  /** Whether the file is here and its signature is right. False if the user stopped it. */
  updateDownload?(onProgress: (p: UpdateProgress) => void): Promise<boolean>;
  updateStop?(): Promise<void>;
  /** What ends when Acorn starts again. */
  updateCloses?(): Promise<UpdateCloses>;
  /** Installs the download and starts Acorn again. Ask the user before. */
  updateInstall?(): Promise<void>;
  /** Whether this is still the message, for where only the page can clear the clipboard. */
  messageCopied?(text: string): Promise<boolean>;
  messageForget?(): Promise<void>;
  vaultsList?(): Promise<VaultChoice>;
  /** Open another vault in its own window. `null`: the usual one. */
  vaultWindow?(name: string | null): Promise<void>;
  networkDevices?(): Promise<NetworkDevices>;
  /** Save some of them as hosts, chosen by address. Returns how many were added. */
  networkImport?(addresses: string[]): Promise<number>;

  connectHost(
    hostId: string,
    cols: number,
    rows: number,
    onEvent: (event: TerminalEvent) => void,
  ): Promise<ConnectResult>;
  quickConnect(
    target: string,
    cols: number,
    rows: number,
    onEvent: (event: TerminalEvent) => void,
  ): Promise<ConnectResult>;
  /** Answer an `auth_prompt` event; `null` cancels that connection. */
  respondAuthPrompt(promptId: string, answers: string[] | null, save: boolean): Promise<void>;
  terminalWrite(sessionId: string, data: Uint8Array): Promise<void>;
  /** Report output as drawn; the backend stops reading from the server while we are behind. */
  terminalAck?(sessionId: string, bytes: number): Promise<void>;
  terminalResize(sessionId: string, cols: number, rows: number): Promise<void>;
  disconnectSession(sessionId: string): Promise<void>;

  // M2–M5 capabilities (optional on test doubles)
  listSnippets?(): Promise<SnippetSummary[]>;
  saveSnippet?(input: SnippetInput): Promise<SnippetSummary>;
  deleteSnippet?(id: string): Promise<void>;
  renderSnippet?(id: string, values: Record<string, string>): Promise<string>;

  listTunnels?(): Promise<TunnelSummary[]>;
  saveTunnel?(input: TunnelInput): Promise<TunnelSummary>;
  deleteTunnel?(id: string): Promise<void>;
  startTunnel?(tunnelId: string, sessionId: string): Promise<ActiveTunnel>;
  stopTunnel?(tunnelId: string): Promise<void>;
  activeTunnels?(): Promise<ActiveTunnel[]>;

  /** Run a command beside the terminal and get what it printed. */
  runCommand?(sessionId: string, command: string): Promise<CommandResult>;
  /** Ask the server which system it runs, and remember it on the host. */
  detectOs?(sessionId: string, hostId: string): Promise<string | null>;
  /** Open a server's file in this computer's text editor and send it back on every save. */
  editRemote?(sessionId: string, path: string, onEvent: (e: EditEvent) => void): Promise<void>;
  /** Copies of an earlier run that never reached their server, newest first. */
  editsUnsent?(): Promise<UnsentCopy[]>;
  /** Deletes such a copy for good. */
  editsDiscard?(id: string): Promise<void>;

  sftpListDir?(sessionId: string, path: string): Promise<[string, RemoteEntry[]]>;
  sftpMkdir?(sessionId: string, path: string): Promise<void>;
  sftpRename?(sessionId: string, from: string, to: string): Promise<void>;
  sftpDelete?(sessionId: string, path: string, isDir: boolean): Promise<void>;
  /** Copies a file or a whole folder. A failed copy resolves with `state: "failed"`. */
  /**
   * Put a file under a free name into a folder of the server. The path comes back as the shell
   * reads it, in quotes if it needs them.
   */
  putFile?(sessionId: string, folder: string, name: string, bytes: Uint8Array): Promise<string>;
  sftpTransfer?(
    sessionId: string,
    direction: "upload" | "download",
    localPath: string,
    remotePath: string,
  ): Promise<TransferJob>;
  /** Copy from one connected server to another, through this computer. */
  sftpCopyBetween?(
    fromSession: string,
    fromPath: string,
    sessionId: string,
    remotePath: string,
  ): Promise<TransferJob>;
  sftpCancel?(id: string): Promise<void>;
  /** List a folder on this computer: its path, its parent, its entries. `null` is home. */
  localListDir?(path: string | null): Promise<[string, string | null, RemoteEntry[]]>;

  /** Create an Ed25519 key in the vault. Only the public half comes back. */
  generateKey?(label: string): Promise<{ credential: CredentialSummary; publicKey: string }>;
  /** `secret`: another one to sign in with. Without it, the one in the vault stays. */
  updateCredential?(
    id: string,
    revision: number,
    label: string,
    username: string | null,
    secret: NewCredentialInput | null,
  ): Promise<CredentialSummary>;
  deleteCredential?(id: string): Promise<void>;
  publicKey?(credentialId: string): Promise<string>;
  /** Add the key to `authorized_keys` on a connected server; false if it was already there. */
  installKey?(credentialId: string, sessionId: string): Promise<boolean>;
  /**
   * Make a key, put it on the host, test it over a second connection, and only then let the host
   * use it. Jump hosts may ask over `onEvent`.
   */
  hostToKey?(hostId: string, onEvent: (event: TerminalEvent) => void): Promise<ToKeyResult>;
  /** Download a look or a list of looks as text. HTTPS only, and only when the user asks. */
  fetchLooks?(url: string): Promise<string>;
  sftpTransfers?(): Promise<TransferJob[]>;

  listThemes?(): Promise<ThemePreset[]>;
  importTheme?(name: string, content: string): Promise<[TerminalTheme, ContrastAudit]>;
  autoFixThemeContrast?(theme: TerminalTheme): Promise<[TerminalTheme, ContrastAudit]>;

  /** Open a web link in the browser. Anything but plain http(s) is refused. */
  openLink?(url: string): Promise<void>;
  /** What was copied, by any program. Null where the page can read it by itself. */
  clipboardText?(): Promise<string | null>;
  /** The copied picture as PNG, where the page is not told about it. */
  clipboardPicture?(): Promise<Uint8Array<ArrayBuffer> | null>;
  detectTerminals?(): Promise<DetectedBackend[]>;
  systemFonts?(): Promise<SystemFont[]>;
  /** Whether there is a graphics chip to draw with. */
  graphicsChip?(): Promise<boolean>;
  launchExternalTerminal?(hostId: string, backendId: string): Promise<void>;

  readExtension?(text: string): Promise<Extension>;
  /** The exact command an action would run, with its values quoted. */
  extensionCommand?(command: string, values: Record<string, string>): Promise<string>;
  /** Creates the file for a recording. Missing where there is no disk to write to. */
  startRecording?(title: string): Promise<RecordingFile>;
  runExtension?(
    sessionId: string,
    command: string,
    values: Record<string, string>,
    columns: number,
    json?: string[],
  ): Promise<ExtensionOutput>;

  exportSshConfig?(): Promise<string>;
  auditVaultHealth?(): Promise<{ findings: HealthFinding[] }>;
  agentStatus?(): Promise<AgentStatus>;
  agentStart?(): Promise<AgentStatus>;
  /** Sign in with the agent at this socket. Empty means the system's. */
  chooseAgent?(path: string): Promise<void>;
  /** Agents of password managers on this computer. */
  agentsFound?(): Promise<{ name: string; path: string }[]>;
  agentStop?(): Promise<AgentStatus>;
  /** What the user has said yes to: a folder that went back in time, and many deletions here. */
  syncFolderNow?(
    folderPath: string,
    acceptOlder: boolean,
    acceptDeletions: boolean,
  ): Promise<SyncResult>;
  syncFolderVaults?(folderPath: string): Promise<FolderVault[]>;
  /** Open a vault from a sync folder on a computer that has none. */
  syncJoin?(folderPath: string, vaultId: string, masterPassword: string): Promise<VaultStatus>;
  /** The same through a folder on one of the user's servers. */
  syncServerNow?(
    hostId: string,
    folder: string,
    acceptOlder: boolean,
    acceptDeletions: boolean,
  ): Promise<SyncResult>;
  /** The computers that the last sync found. */
  syncComputers?(): Promise<SyncComputer[]>;
  syncServerVaults?(at: ServerSignIn): Promise<ServerLook>;
  syncServerJoin?(at: ServerSignIn, vaultId: string, masterPassword: string): Promise<VaultStatus>;
  openOldVault?(): Promise<VaultStatus>;
  /** The backend checks the master password: a backup holds every key. */
  exportBackup?(masterPassword: string, passphrase: string, outputPath: string): Promise<number>;
  importBackup?(passphrase: string, inputPath: string): Promise<Restore>;
}

/** Terminal output arrives as raw bytes, everything else as JSON. */
function eventChannel(onEvent: (event: TerminalEvent) => void) {
  const channel = new Channel<ArrayBuffer | TerminalEvent>();
  channel.onmessage = (msg) =>
    onEvent(msg instanceof ArrayBuffer ? { type: "data", bytes: new Uint8Array(msg) } : msg);
  return channel;
}

class TauriBackendClient implements BackendClient {
  private readonly writes = new Map<string, WriteQueue>();

  vaultStatus(): Promise<VaultStatus> {
    return invoke("vault_status");
  }

  createVault(
    name: string,
    masterPassword: string,
  ): Promise<{ recoveryKey: string; status: VaultStatus }> {
    return invoke("vault_create", { name, masterPassword });
  }

  unlockVault(masterPassword: string): Promise<VaultStatus> {
    return invoke("vault_unlock", { masterPassword });
  }

  unlockWithRecovery(recoveryKey: string): Promise<VaultStatus> {
    return invoke("vault_unlock_recovery", { recoveryKey });
  }

  lockVault(): Promise<VaultStatus> {
    return invoke("vault_lock");
  }

  touchActivity(): Promise<void> {
    return invoke("vault_touch");
  }

  askForAttention(): Promise<void> {
    return invoke("window_attention");
  }

  setAutoLock(minutes: number, withScreen: boolean): Promise<void> {
    return invoke("vault_auto_lock", { minutes, withScreen });
  }

  listHosts(): Promise<HostSummary[]> {
    return invoke("hosts_list");
  }

  saveHost(input: HostInput): Promise<HostSummary> {
    return invoke("hosts_save", { input });
  }

  placeHost(
    id: string,
    revision: number,
    uplink: string | null,
    uplinkPort: string | null,
  ): Promise<HostSummary> {
    return invoke("hosts_place", { id, revision, uplink, uplinkPort });
  }

  chooseAddresses(chosen: Record<string, string>): Promise<void> {
    return invoke("hosts_use_addresses", { chosen });
  }

  neighbours(sessionId: string): Promise<Neighbour[]> {
    return invoke("hosts_neighbours", { sessionId });
  }

  deleteHost(id: string): Promise<void> {
    return invoke("hosts_delete", { id });
  }

  listGroups(): Promise<GroupSummary[]> {
    return invoke("groups_list");
  }

  saveGroup(input: GroupInput): Promise<GroupSummary> {
    return invoke("groups_save", { input });
  }

  deleteGroup(id: string): Promise<void> {
    return invoke("groups_delete", { id });
  }

  listCredentials(): Promise<CredentialSummary[]> {
    return invoke("credentials_list");
  }

  createCredential(input: NewCredentialInput): Promise<CredentialSummary> {
    return invoke("credentials_create", { input });
  }

  listKnownHosts(): Promise<KnownHostSummary[]> {
    return invoke("known_hosts_list");
  }

  trustHostKey(
    hostname: string,
    port: number,
    algorithm: string,
    publicKey: string,
  ): Promise<void> {
    return invoke("known_hosts_trust", { hostname, port, algorithm, publicKey });
  }

  takeAnnouncedKeys(id: string): Promise<void> {
    return invoke("known_hosts_take_announced", { id });
  }

  removeKnownHost(hostname: string, port: number): Promise<void> {
    return invoke("known_hosts_remove", { hostname, port });
  }

  importOpenSshDefaults(): Promise<ImportReport> {
    return invoke("import_openssh_defaults");
  }

  choosePath(what: WantedPath): Promise<string | null> {
    return invoke("path_choose", { what });
  }

  otherAppFiles(): Promise<string[]> {
    return invoke("other_app_files");
  }

  otherAppRead(path: string): Promise<OtherApp> {
    return invoke("other_app_read", { path });
  }

  otherAppImport(path: string): Promise<number> {
    return invoke("other_app_import", { path });
  }

  importKeyFiles(): Promise<KeyImport> {
    return invoke("import_key_files");
  }

  messageRead(text?: string): Promise<FoundServer[] | null> {
    return invoke("message_read", { text: text ?? null });
  }

  messageTake(chosen: TakenServer[], clearClipboard: boolean): Promise<number> {
    return invoke("message_take", { chosen, clearClipboard });
  }

  vaultsList(): Promise<VaultChoice> {
    return invoke("vaults_list");
  }

  vaultWindow(name: string | null): Promise<void> {
    return invoke("vault_window", { name });
  }

  crashNote(): Promise<string | null> {
    return invoke("crash_note");
  }
  crashNoteForget(): Promise<void> {
    return invoke("crash_note_forget");
  }
  updateWay(): Promise<UpdateWay> {
    return invoke("update_way");
  }
  updateLook(): Promise<string | null> {
    return invoke("update_look");
  }
  updateDownload(onProgress: (p: UpdateProgress) => void): Promise<boolean> {
    const channel = new Channel<UpdateProgress>();
    channel.onmessage = onProgress;
    return invoke("update_download", { onProgress: channel });
  }
  updateStop(): Promise<void> {
    return invoke("update_stop");
  }
  updateCloses(): Promise<UpdateCloses> {
    return invoke("update_closes");
  }
  updateInstall(): Promise<void> {
    return invoke("update_install");
  }
  messageCopied(text: string): Promise<boolean> {
    return invoke("message_copied", { text });
  }

  messageForget(): Promise<void> {
    return invoke("message_forget");
  }

  networkDevices(): Promise<NetworkDevices> {
    return invoke("network_devices");
  }

  networkImport(addresses: string[]): Promise<number> {
    return invoke("network_import", { addresses });
  }

  connectHost(
    hostId: string,
    cols: number,
    rows: number,
    onEvent: (event: TerminalEvent) => void,
  ): Promise<ConnectResult> {
    const channel = eventChannel(onEvent);
    return invoke("ssh_connect_host", { hostId, cols, rows, onEvent: channel });
  }

  quickConnect(
    target: string,
    cols: number,
    rows: number,
    onEvent: (event: TerminalEvent) => void,
  ): Promise<ConnectResult> {
    const channel = eventChannel(onEvent);
    return invoke("ssh_quick_connect", { target, cols, rows, onEvent: channel });
  }

  respondAuthPrompt(promptId: string, answers: string[] | null, save: boolean): Promise<void> {
    return invoke("ssh_auth_respond", { promptId, answers, save });
  }

  terminalWrite(sessionId: string, data: Uint8Array): Promise<void> {
    let queue = this.writes.get(sessionId);
    if (!queue) {
      queue = new WriteQueue((d) => invoke("ssh_write", d, { headers: { session: sessionId } }));
      this.writes.set(sessionId, queue);
    }
    return queue.push(data);
  }

  terminalAck(sessionId: string, bytes: number): Promise<void> {
    return invoke("ssh_ack", { sessionId, bytes });
  }

  terminalResize(sessionId: string, cols: number, rows: number): Promise<void> {
    return invoke("ssh_resize", { sessionId, cols, rows });
  }

  disconnectSession(sessionId: string): Promise<void> {
    this.writes.delete(sessionId);
    return invoke("ssh_disconnect", { sessionId });
  }

  editsUnsent(): Promise<UnsentCopy[]> {
    return invoke("edits_unsent");
  }

  editsDiscard(id: string): Promise<void> {
    return invoke("edits_discard", { id });
  }

  listSnippets(): Promise<SnippetSummary[]> {
    return invoke("snippets_list");
  }

  saveSnippet(input: SnippetInput): Promise<SnippetSummary> {
    return invoke("snippets_save", { input });
  }

  deleteSnippet(id: string): Promise<void> {
    return invoke("snippets_delete", { id });
  }

  renderSnippet(id: string, values: Record<string, string>): Promise<string> {
    return invoke("snippets_render", { id, values });
  }

  listTunnels(): Promise<TunnelSummary[]> {
    return invoke("tunnels_list");
  }

  saveTunnel(input: TunnelInput): Promise<TunnelSummary> {
    return invoke("tunnels_save", { input });
  }

  deleteTunnel(id: string): Promise<void> {
    return invoke("tunnels_delete", { id });
  }

  startTunnel(tunnelId: string, sessionId: string): Promise<ActiveTunnel> {
    return invoke("tunnel_start", { tunnelId, sessionId });
  }

  stopTunnel(tunnelId: string): Promise<void> {
    return invoke("tunnel_stop", { tunnelId });
  }

  runCommand(sessionId: string, command: string): Promise<CommandResult> {
    return invoke("session_run", { sessionId, command });
  }

  detectOs(sessionId: string, hostId: string): Promise<string | null> {
    return invoke("host_detect_os", { sessionId, hostId });
  }

  editRemote(sessionId: string, path: string, onEvent: (e: EditEvent) => void): Promise<void> {
    const channel = new Channel<EditEvent>();
    channel.onmessage = onEvent;
    return invoke("remote_edit", { sessionId, path, onEvent: channel });
  }

  activeTunnels(): Promise<ActiveTunnel[]> {
    return invoke("tunnels_active");
  }

  async sftpListDir(sessionId: string, path: string): Promise<[string, RemoteEntry[]]> {
    const [canonical, entries] = await invoke<[string, RemoteEntry[]]>("sftp_list_dir", {
      sessionId,
      path,
    });
    return [canonical, entries.map(normalizeRemoteEntry)];
  }

  sftpMkdir(sessionId: string, path: string): Promise<void> {
    return invoke("sftp_mkdir", { sessionId, path });
  }

  sftpRename(sessionId: string, from: string, to: string): Promise<void> {
    return invoke("sftp_rename", { sessionId, from, to });
  }

  sftpDelete(sessionId: string, path: string, isDir: boolean): Promise<void> {
    return invoke("sftp_delete", { sessionId, path, isDir });
  }

  putFile(sessionId: string, folder: string, name: string, bytes: Uint8Array): Promise<string> {
    // Headers carry ASCII only.
    const headers = {
      session: sessionId,
      folder: encodeURIComponent(folder),
      name: encodeURIComponent(name),
    };
    return invoke("files_put", bytes, { headers });
  }

  sftpTransfer(
    sessionId: string,
    direction: "upload" | "download",
    localPath: string,
    remotePath: string,
  ): Promise<TransferJob> {
    return invoke("sftp_transfer", { sessionId, direction, localPath, remotePath });
  }

  sftpCopyBetween(
    fromSession: string,
    fromPath: string,
    sessionId: string,
    remotePath: string,
  ): Promise<TransferJob> {
    return invoke("sftp_copy_between", { fromSession, fromPath, sessionId, remotePath });
  }

  sftpCancel(id: string): Promise<void> {
    return invoke("sftp_cancel", { id });
  }

  localListDir(path: string | null): Promise<[string, string | null, RemoteEntry[]]> {
    return invoke("local_list_dir", { path });
  }

  generateKey(label: string): Promise<{ credential: CredentialSummary; publicKey: string }> {
    return invoke("keys_generate", { label });
  }

  updateCredential(
    id: string,
    revision: number,
    label: string,
    username: string | null,
    secret: NewCredentialInput | null,
  ): Promise<CredentialSummary> {
    return invoke("credentials_update", { id, revision, label, username, input: secret });
  }

  deleteCredential(id: string): Promise<void> {
    return invoke("credentials_delete", { id });
  }

  publicKey(credentialId: string): Promise<string> {
    return invoke("keys_public", { credentialId });
  }

  installKey(credentialId: string, sessionId: string): Promise<boolean> {
    return invoke("keys_install", { credentialId, sessionId });
  }

  hostToKey(hostId: string, onEvent: (event: TerminalEvent) => void): Promise<ToKeyResult> {
    return invoke("hosts_to_key", { hostId, onEvent: eventChannel(onEvent) });
  }

  fetchLooks(url: string): Promise<string> {
    return invoke("looks_fetch", { url });
  }

  sftpTransfers(): Promise<TransferJob[]> {
    return invoke("sftp_transfers");
  }

  async listThemes(): Promise<ThemePreset[]> {
    return readPresets(await invoke("themes_list"));
  }

  async importTheme(name: string, content: string): Promise<[TerminalTheme, ContrastAudit]> {
    return readAudited(await invoke("themes_import", { name, content }));
  }

  async autoFixThemeContrast(theme: TerminalTheme): Promise<[TerminalTheme, ContrastAudit]> {
    return readAudited(await invoke("themes_auto_fix_contrast", { theme: themeForRust(theme) }));
  }

  clipboardText(): Promise<string | null> {
    return invoke("clipboard_text");
  }
  async clipboardPicture(): Promise<Uint8Array<ArrayBuffer> | null> {
    const png = new Uint8Array(await invoke<ArrayBuffer>("clipboard_picture"));
    return png.length ? png : null;
  }
  openLink(url: string): Promise<void> {
    return invoke("link_open", { url });
  }

  detectTerminals(): Promise<DetectedBackend[]> {
    return invoke("terminals_detect");
  }

  systemFonts(): Promise<SystemFont[]> {
    return invoke("fonts_list");
  }

  graphicsChip(): Promise<boolean> {
    return invoke("graphics_chip");
  }

  launchExternalTerminal(hostId: string, backendId: string): Promise<void> {
    return invoke("terminal_launch_external", { hostId, backendId });
  }

  readExtension(text: string): Promise<Extension> {
    return invoke("extension_read", { text });
  }

  extensionCommand(command: string, values: Record<string, string>): Promise<string> {
    return invoke("extension_command", { command, values });
  }

  async startRecording(title: string): Promise<RecordingFile> {
    const { id, path } = await invoke<{ id: number; path: string }>("recording_start", { title });
    return {
      path,
      append: (text) => invoke("recording_append", { id, text }),
      close: () => void invoke("recording_stop", { id }).catch(() => {}),
    };
  }

  runExtension(
    sessionId: string,
    command: string,
    values: Record<string, string>,
    columns: number,
    json?: string[],
  ): Promise<ExtensionOutput> {
    return invoke("extension_run", { sessionId, command, values, columns, json });
  }

  exportSshConfig(): Promise<string> {
    return invoke("ssh_config_export");
  }

  auditVaultHealth(): Promise<{ findings: HealthFinding[] }> {
    return invoke("vault_health_audit");
  }

  agentStatus(): Promise<AgentStatus> {
    return invoke("agent_status");
  }

  agentStart(): Promise<AgentStatus> {
    return invoke("agent_start");
  }

  chooseAgent(path: string): Promise<void> {
    return invoke("agent_use", { path: path || null });
  }

  agentsFound(): Promise<{ name: string; path: string }[]> {
    return invoke("agents_found");
  }

  agentStop(): Promise<AgentStatus> {
    return invoke("agent_stop");
  }

  syncFolderNow(
    folderPath: string,
    acceptOlder: boolean,
    acceptDeletions: boolean,
  ): Promise<SyncResult> {
    return invoke("sync_folder_now", { folderPath, acceptOlder, acceptDeletions });
  }

  syncFolderVaults(folderPath: string): Promise<FolderVault[]> {
    return invoke("sync_folder_vaults", { folderPath });
  }

  syncJoin(folderPath: string, vaultId: string, masterPassword: string): Promise<VaultStatus> {
    return invoke("sync_join", { folderPath, vaultId, masterPassword });
  }

  syncServerNow(
    hostId: string,
    folder: string,
    acceptOlder: boolean,
    acceptDeletions: boolean,
  ): Promise<SyncResult> {
    return invoke("sync_server_now", { hostId, folder, acceptOlder, acceptDeletions });
  }

  syncComputers(): Promise<SyncComputer[]> {
    return invoke("sync_computers");
  }

  syncServerVaults(at: ServerSignIn): Promise<ServerLook> {
    const { address, password, folder, trusted } = at;
    return invoke("sync_server_vaults", { address, password, folder, trusted });
  }

  syncServerJoin(at: ServerSignIn, vaultId: string, masterPassword: string): Promise<VaultStatus> {
    const { address, password, folder, trusted } = at;
    return invoke("sync_server_join", {
      address,
      password,
      folder,
      trusted,
      vaultId,
      masterPassword,
    });
  }

  changeMasterPassword(current: string, newPassword: string): Promise<void> {
    return invoke("vault_change_password", { current, newPassword });
  }

  renewRecoveryKey(masterPassword: string): Promise<string> {
    return invoke("vault_renew_recovery_key", { masterPassword });
  }

  openOldVault(): Promise<VaultStatus> {
    return invoke("vault_use_old");
  }

  exportBackup(masterPassword: string, passphrase: string, outputPath: string): Promise<number> {
    return invoke("vault_backup_export", { masterPassword, passphrase, outputPath });
  }

  importBackup(passphrase: string, inputPath: string): Promise<Restore> {
    return invoke("vault_backup_import", { passphrase, inputPath });
  }
}

export function normalizeRemoteEntry(raw: Partial<RemoteEntry>): RemoteEntry {
  const kind = raw.kind;
  const isDir = typeof raw.is_dir === "boolean" ? raw.is_dir : kind === "directory";
  return {
    name: raw.name ?? "",
    path: raw.path ?? "",
    kind: kind ?? (isDir ? "directory" : "file"),
    is_dir: isDir,
    size: typeof raw.size === "number" ? raw.size : 0,
    permissions: typeof raw.permissions === "number" ? raw.permissions : null,
    modified_at: typeof raw.modified_at === "number" ? raw.modified_at : null,
  };
}

export function createDefaultClient(): BackendClient {
  return new TauriBackendClient();
}
