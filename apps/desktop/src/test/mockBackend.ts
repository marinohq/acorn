import type { BackendClient } from "../api/client";
import { nextRevision, put } from "../api/demoClient";
import type {
  AuthPrompt,
  ConnectResult,
  CredentialSummary,
  GroupInput,
  GroupSummary,
  HostInput,
  HostSummary,
  ImportReport,
  KeyImport,
  KnownHostSummary,
  NewCredentialInput,
  TerminalEvent,
  VaultStatus,
} from "../types";

/** In-memory BackendClient double shared by the UI tests. Holds no real secrets. */
export class MockBackend implements BackendClient {
  status: VaultStatus = {
    exists: false,
    unlocked: false,
    vaultId: null,
    vaultName: null,
    keychainEnabled: false,
  };
  hosts: HostSummary[] = [];
  groups: GroupSummary[] = [];
  credentials: CredentialSummary[] = [];
  knownHosts: KnownHostSummary[] = [];
  connectBehavior: "ok" | "unknown" | "mismatch" = "ok";
  private password = "";
  private sessionSeq = 0;

  async vaultStatus(): Promise<VaultStatus> {
    return { ...this.status };
  }
  async createVault(name: string, masterPassword: string) {
    this.password = masterPassword;
    this.status = {
      exists: true,
      unlocked: true,
      vaultId: "01900000-0000-7000-8000-000000000001",
      vaultName: name,
      keychainEnabled: false,
    };
    return {
      recoveryKey: "TEST-0000-0000-0000-0000-0000-0000",
      status: { ...this.status },
    };
  }
  async unlockVault(masterPassword: string): Promise<VaultStatus> {
    if (masterPassword !== this.password) throw new Error("Wrong master password");
    this.status.unlocked = true;
    return { ...this.status };
  }
  async unlockWithRecovery(): Promise<VaultStatus> {
    this.status.unlocked = true;
    return { ...this.status };
  }
  async lockVault(): Promise<VaultStatus> {
    this.status.unlocked = false;
    return { ...this.status };
  }
  async touchActivity(): Promise<void> {}
  async listHosts(): Promise<HostSummary[]> {
    return [...this.hosts];
  }
  async saveHost(input: HostInput): Promise<HostSummary> {
    const saved: HostSummary = {
      ...input,
      id: input.id ?? `h-${this.hosts.length + 1}`,
      revision: nextRevision(this.hosts, input),
    };
    this.hosts = put(this.hosts, saved);
    return saved;
  }
  async placeHost(id: string, revision: number, uplink: string | null, uplinkPort: string | null) {
    const old = this.hosts.find((h) => h.id === id);
    if (!old) throw new Error("host not found");
    const next = nextRevision(this.hosts, { id, revision });
    const saved: HostSummary = { ...old, revision: next, uplink, uplinkPort };
    this.hosts = put(this.hosts, saved);
    return saved;
  }
  async deleteHost(id: string): Promise<void> {
    this.hosts = this.hosts.filter((h) => h.id !== id);
  }
  async listGroups(): Promise<GroupSummary[]> {
    return [...this.groups];
  }
  async saveGroup(input: GroupInput): Promise<GroupSummary> {
    const old = this.groups.find((g) => g.id === input.id);
    const saved: GroupSummary = {
      ...input,
      id: input.id ?? `g-${this.groups.length + 1}`,
      revision: nextRevision(this.groups, input),
      parentId: old?.parentId ?? null,
    };
    this.groups = put(this.groups, saved);
    return saved;
  }
  async deleteGroup(id: string): Promise<void> {
    this.groups = this.groups.filter((g) => g.id !== id);
  }
  async listCredentials(): Promise<CredentialSummary[]> {
    return [...this.credentials];
  }
  async createCredential(input: NewCredentialInput): Promise<CredentialSummary> {
    const c: CredentialSummary = {
      id: `c-${this.credentials.length + 1}`,
      revision: 1,
      label: input.label,
      username: input.username,
      method: input.method,
    };
    this.credentials.push(c);
    return c;
  }
  async listKnownHosts(): Promise<KnownHostSummary[]> {
    return [...this.knownHosts];
  }
  async trustHostKey(): Promise<void> {
    this.connectBehavior = "ok";
  }
  async takeAnnouncedKeys(_id: string): Promise<void> {}
  async removeKnownHost(): Promise<void> {
    this.connectBehavior = "unknown";
  }
  async importKeyFiles(): Promise<KeyImport> {
    return { keysImported: 0, skipped: [] };
  }
  async importOpenSshDefaults(): Promise<ImportReport> {
    this.hosts.push({
      id: "h-imp-1",
      revision: 1,
      label: "prod-web",
      hostname: "10.0.1.5",
      port: 22,
      username: "deploy",
      groupId: null,
      tags: ["web"],
      environment: "prod",
      credentialId: null,
      notes: null,
    });
    return { hostsImported: 1, knownHostsImported: 2, warnings: [] };
  }
  async connectHost(
    hostId: string,
    _cols: number,
    _rows: number,
    _onEvent: (ev: TerminalEvent) => void,
  ): Promise<ConnectResult> {
    const h = this.hosts.find((x) => x.id === hostId);
    const hostname = h?.hostname ?? "unknown";
    const port = h?.port ?? 22;
    if (this.connectBehavior === "unknown") {
      return {
        status: "host_key_issue",
        issue: {
          kind: "unknown",
          hostname,
          port,
          algorithm: "ssh-ed25519",
          fingerprint: "SHA256:FIRSTSEENFINGERPRINT",
          publicKey: "AAAAC3NzaC1lZDI1NTE5AAAAITEST",
        },
      };
    }
    if (this.connectBehavior === "mismatch") {
      return {
        status: "host_key_issue",
        issue: {
          kind: "mismatch",
          hostname,
          port,
          algorithm: "ssh-ed25519",
          knownFingerprints: ["SHA256:OLDFINGERPRINT"],
          presentedFingerprint: "SHA256:NEWFINGERPRINT",
        },
      };
    }
    this.sessionSeq += 1;
    return {
      status: "connected",
      sessionId: `sess-${this.sessionSeq}`,
      hostFingerprint: "SHA256:OK",
    };
  }
  async quickConnect(
    target: string,
    _cols: number,
    _rows: number,
    _onEvent: (ev: TerminalEvent) => void,
  ): Promise<ConnectResult> {
    return { status: "connected", sessionId: `q-${target}`, hostFingerprint: "SHA256:QUICK" };
  }
  authResponses: Array<{ promptId: string; answers: string[] | null; save: boolean }> = [];
  private authWaiters = new Map<string, (answers: string[] | null) => void>();
  /** Raise a prompt the way the backend does and wait for the UI's answer. */
  askAuth(onEvent: (ev: TerminalEvent) => void, prompt: AuthPrompt): Promise<string[] | null> {
    return new Promise((resolve) => {
      this.authWaiters.set(prompt.promptId, resolve);
      onEvent({ type: "auth_prompt", prompt });
    });
  }
  async respondAuthPrompt(
    promptId: string,
    answers: string[] | null,
    save: boolean,
  ): Promise<void> {
    this.authResponses.push({ promptId, answers, save });
    this.authWaiters.get(promptId)?.(answers);
  }
  writes: Array<{ sessionId: string; text: string }> = [];
  async terminalWrite(sessionId: string, data: Uint8Array): Promise<void> {
    this.writes.push({ sessionId, text: new TextDecoder().decode(new Uint8Array(data)) });
  }
  async terminalResize(): Promise<void> {}
  async disconnectSession(): Promise<void> {}
}
