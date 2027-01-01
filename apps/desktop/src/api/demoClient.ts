import { isProtected } from "../lib/environment";
import { UI_PREFS_STORAGE_KEY } from "../lib/settings";
import type {
  ActiveTunnel,
  AgentStatus,
  ConnectResult,
  ContrastAudit,
  CredentialSummary,
  DetectedBackend,
  Extension,
  ExtensionOutput,
  GroupInput,
  GroupSummary,
  HostInput,
  HostSummary,
  ImportReport,
  KnownHostSummary,
  Neighbour,
  NewCredentialInput,
  RemoteEntry,
  SnippetInput,
  SnippetSummary,
  SyncComputer,
  SyncResult,
  SystemFont,
  TerminalEvent,
  TerminalTheme,
  ThemePreset,
  ToKeyResult,
  TransferJob,
  TunnelInput,
  TunnelSummary,
  UnsentCopy,
  VaultStatus,
} from "../types";
import type { BackendClient, WantedPath } from "./client";
import { DemoShell } from "./demoShell";

function hexRgb(h: number) {
  return { r: (h >> 16) & 255, g: (h >> 8) & 255, b: h & 255 };
}

function makeDemoPreset(
  id: string,
  name: string,
  isDark: boolean,
  bg: number,
  fg: number,
  cursor: number,
  sel: number,
  accent: number,
  danger: number,
): ThemePreset {
  const background = hexRgb(bg);
  const foreground = hexRgb(fg);
  const surface = isDark
    ? {
        r: Math.min(255, background.r + 12),
        g: Math.min(255, background.g + 12),
        b: Math.min(255, background.b + 16),
      }
    : {
        r: Math.max(0, background.r - 10),
        g: Math.max(0, background.g - 10),
        b: Math.max(0, background.b - 10),
      };
  const elevated = isDark
    ? {
        r: Math.min(255, background.r + 24),
        g: Math.min(255, background.g + 24),
        b: Math.min(255, background.b + 30),
      }
    : {
        r: Math.max(0, background.r - 20),
        g: Math.max(0, background.g - 20),
        b: Math.max(0, background.b - 20),
      };
  const border = isDark
    ? {
        r: Math.min(255, background.r + 42),
        g: Math.min(255, background.g + 44),
        b: Math.min(255, background.b + 54),
      }
    : {
        r: Math.max(0, background.r - 40),
        g: Math.max(0, background.g - 40),
        b: Math.max(0, background.b - 40),
      };
  const muted = {
    r: Math.round(foreground.r * 0.68 + background.r * 0.32),
    g: Math.round(foreground.g * 0.68 + background.g * 0.32),
    b: Math.round(foreground.b * 0.68 + background.b * 0.32),
  };
  const normal = [
    hexRgb(0x45475a),
    hexRgb(danger),
    hexRgb(0xa6e3a1),
    hexRgb(0xf9e2af),
    hexRgb(accent),
    hexRgb(0xf5c2e7),
    hexRgb(0x94e2d5),
    foreground,
  ];
  return {
    id,
    name,
    terminal: {
      name,
      background,
      foreground,
      cursor: hexRgb(cursor),
      selection_background: hexRgb(sel),
      ansi: [...normal, ...normal],
    },
    ui: {
      is_dark: isDark,
      background,
      surface,
      surface_elevated: elevated,
      border,
      text: foreground,
      text_muted: muted,
      accent: hexRgb(accent),
      danger: hexRgb(danger),
    },
  };
}

const DEMO_THEMES: ThemePreset[] = [
  makeDemoPreset(
    "catppuccin-mocha",
    "Catppuccin Mocha",
    true,
    0x1e1e2e,
    0xcdd6f4,
    0xf5e0dc,
    0x585b70,
    0x89b4fa,
    0xf38ba8,
  ),
  makeDemoPreset(
    "catppuccin-macchiato",
    "Catppuccin Macchiato",
    true,
    0x24273a,
    0xcad3f5,
    0xf4dbd6,
    0x5b6078,
    0x8aadf4,
    0xed8796,
  ),
  makeDemoPreset(
    "catppuccin-frappe",
    "Catppuccin Frappe",
    true,
    0x303446,
    0xc6d0f5,
    0xf2d5cf,
    0x626880,
    0x8caaee,
    0xe78284,
  ),
  makeDemoPreset(
    "catppuccin-latte",
    "Catppuccin Latte",
    false,
    0xeff1f5,
    0x4c4f69,
    0xdc8a78,
    0xacb0be,
    0x1e66f5,
    0xd20f39,
  ),
  makeDemoPreset(
    "serika-dark",
    "Serika Dark",
    true,
    0x323437,
    0xd1d0c5,
    0xe2b714,
    0x4c4f54,
    0xe2b714,
    0xca4754,
  ),
  makeDemoPreset(
    "serika-light",
    "Serika Light",
    false,
    0xe1e1e3,
    0x323437,
    0xe2b714,
    0xd1d0c5,
    0xb58900,
    0xca4754,
  ),
  makeDemoPreset(
    "carbon",
    "Carbon",
    true,
    0x313131,
    0xf5e6c8,
    0xf66e0d,
    0x4b4b4b,
    0xf66e0d,
    0xe72d2d,
  ),
  makeDemoPreset(
    "botanical",
    "Botanical",
    true,
    0x2d433e,
    0xeaf1f3,
    0x92b4a7,
    0x436059,
    0x92b4a7,
    0xe06c75,
  ),
  makeDemoPreset("8008", "8008", true, 0x333a45, 0xe9ecf0, 0xf44c7f, 0x4a5464, 0xf44c7f, 0xda3333),
  makeDemoPreset(
    "olivia",
    "Olivia",
    true,
    0x1c1b1d,
    0xf2efed,
    0xdeaf9d,
    0x363438,
    0xdeaf9d,
    0xcf6679,
  ),
  makeDemoPreset(
    "laser",
    "Laser",
    true,
    0x221b44,
    0xdbe7e8,
    0x009eaf,
    0x3c2e78,
    0x009eaf,
    0xff4c78,
  ),
  makeDemoPreset(
    "miami-nights",
    "Miami Nights",
    true,
    0x18181a,
    0xeeeeee,
    0xe4609b,
    0x313136,
    0x47bac0,
    0xe4609b,
  ),
  makeDemoPreset(
    "bento",
    "Bento",
    true,
    0x2d394d,
    0xfffaf8,
    0xff7a90,
    0x4a5b78,
    0xff7a90,
    0xee2a3a,
  ),
  makeDemoPreset(
    "cyberspace",
    "Cyberspace",
    true,
    0x181c18,
    0xc2fbe1,
    0x00ce7c,
    0x2a362a,
    0x00ce7c,
    0xff5f5f,
  ),
  makeDemoPreset("mizu", "Mizu", true, 0x253746, 0xeaf5f8, 0x85c1e9, 0x3b5368, 0x85c1e9, 0xf38ba8),
  makeDemoPreset(
    "tokyo-night",
    "Tokyo Night",
    true,
    0x1a1b26,
    0xc0caf5,
    0xc0caf5,
    0x33467c,
    0x7aa2f7,
    0xf7768e,
  ),
  makeDemoPreset(
    "gruvbox-dark",
    "Gruvbox Dark",
    true,
    0x282828,
    0xebdbb2,
    0xebdbb2,
    0x504945,
    0x83a598,
    0xfb4934,
  ),
  makeDemoPreset("nord", "Nord", true, 0x2e3440, 0xd8dee9, 0xd8dee9, 0x434c5e, 0x88c0d0, 0xbf616a),
  makeDemoPreset(
    "dracula",
    "Dracula",
    true,
    0x282a36,
    0xf8f8f2,
    0xf8f8f2,
    0x44475a,
    0xbd93f9,
    0xff5555,
  ),
  makeDemoPreset(
    "rose-pine",
    "Rose Pine",
    true,
    0x191724,
    0xe0def4,
    0x524f67,
    0x403d52,
    0xc4a7e7,
    0xeb6f92,
  ),
  makeDemoPreset(
    "kanagawa",
    "Kanagawa Wave",
    true,
    0x1f1f28,
    0xdcd7ba,
    0xc8c093,
    0x2d4f67,
    0x7e9cd8,
    0xc34043,
  ),
  makeDemoPreset(
    "everforest-dark",
    "Everforest Dark",
    true,
    0x2d353b,
    0xd3c6aa,
    0xa7c080,
    0x475258,
    0xa7c080,
    0xe67e80,
  ),
  makeDemoPreset(
    "ayu-mirage",
    "Ayu Mirage",
    true,
    0x1f2430,
    0xcbccc6,
    0xffcc66,
    0x33415e,
    0xffcc66,
    0xf28779,
  ),
  makeDemoPreset(
    "monokai-pro",
    "Monokai Pro",
    true,
    0x2d2a2e,
    0xfcfcfa,
    0xffd866,
    0x403e41,
    0xffd866,
    0xff6188,
  ),
  makeDemoPreset(
    "one-dark",
    "One Dark",
    true,
    0x282c34,
    0xabb2bf,
    0x528bff,
    0x3e4451,
    0x61afef,
    0xe06c75,
  ),
];

/** Example answers for the preview, keyed by the program a list asks. */
const DEMO_LISTS: Record<string, string[][]> = {
  "docker ps": [
    ["caddy", "Up 12 days", "caddy:2.8"],
    ["grafana", "Up 12 days", "grafana/grafana:11.4.0"],
    ["paperless", "Up 3 hours (healthy)", "paperless-ngx:2.13"],
    ["old-import", "Exited (1) 2 weeks ago", "python:3.12"],
  ],
  "systemctl list-units --state=failed": [["backup.service", "failed"]],
  "df ": [
    ["/", "61%", "38G", "98G"],
    ["/srv", "93%", "140G", "2.0T"],
  ],
};

/**
 * Interactive local demo backend (`?demo=1`) for visual previews and UI showcase.
 * Zero network calls, zero real credentials.
 */
/** The revision a saved item gets. Refuses like the real backend when the form is out of date. */
export function nextRevision(
  items: ReadonlyArray<{ id: string; revision: number }>,
  input: { id?: string; revision?: number | null },
): number {
  if (!input.id) return 1;
  const now = items.find((i) => i.id === input.id);
  if (!now) throw new Error("This was deleted in the meantime. Nothing was saved.");
  if (now.revision !== input.revision)
    throw new Error(
      "This was changed in the meantime, by a sync or another program. Nothing was saved. Open it again to see the newer version.",
    );
  return now.revision + 1;
}

/** The list with a saved item in its old place, or at the end if it is new. */
export function put<T extends { id: string }>(items: readonly T[], saved: T): T[] {
  return items.some((i) => i.id === saved.id)
    ? items.map((i) => (i.id === saved.id ? saved : i))
    : [...items, saved];
}

export class DemoBackendClient implements BackendClient {
  private unlocked = true;
  private agentRunning = true;
  private hosts: HostSummary[] = [
    {
      id: "host-prod-api",
      revision: 1,
      label: "prod-api-eu1",
      hostname: "10.24.0.14",
      port: 22,
      username: "deploy",
      groupId: "grp-prod",
      tags: ["ubuntu", "eu-west", "critical"],
      environment: "prod",
      credentialId: "cred-ed25519",
      notes: "Primary production API node behind bastion-edge",
      jumpHosts: ["host-bastion"],
      osc52Clipboard: false,
      confirmMultilinePaste: true,
      shouldConfirmMultilinePaste: true,
      preferMosh: true,
      preferredTerminal: "kitty",
    },
    {
      id: "host-prod-pg",
      revision: 1,
      label: "prod-pg-primary",
      hostname: "10.24.1.8",
      port: 22,
      username: "postgres",
      groupId: "grp-prod",
      tags: ["postgres", "debian"],
      environment: "prod",
      credentialId: "cred-ed25519",
      notes: "PostgreSQL 17 primary",
      jumpHosts: ["host-bastion"],
      osc52Clipboard: false,
      confirmMultilinePaste: true,
      shouldConfirmMultilinePaste: true,
    },
    {
      id: "host-bastion",
      revision: 1,
      label: "bastion-edge",
      hostname: "bastion.acorn.internal",
      port: 2222,
      username: "ops",
      groupId: "grp-prod",
      tags: ["jump", "debian"],
      environment: "prod",
      credentialId: "cred-agent",
      notes: "Zero-agent-forwarding ProxyJump bastion",
    },
    {
      id: "host-staging-k8s",
      revision: 1,
      label: "staging-k8s-01",
      hostname: "10.40.2.19",
      port: 22,
      username: "ubuntu",
      groupId: "grp-staging",
      tags: ["k8s", "ubuntu", "eu-west"],
      environment: "staging",
      credentialId: "cred-ed25519",
      notes: "Staging cluster control plane",
      osc52Clipboard: true,
    },
    {
      id: "host-dev-rust",
      revision: 1,
      label: "dev-rust-box",
      hostname: "dev.local.lan",
      port: 22,
      username: "dev",
      groupId: "grp-dev",
      tags: ["fedora", "kitty", "mosh"],
      environment: "dev",
      credentialId: "cred-agent",
      notes: "High-core Fedora build server",
      preferMosh: true,
      preferredTerminal: "kitty",
    },
    {
      id: "host-staging-redis",
      revision: 1,
      label: "staging-cache",
      hostname: "10.40.3.7",
      port: 22,
      username: "admin",
      groupId: "grp-staging",
      tags: ["redis", "debian"],
      environment: "staging",
      credentialId: "cred-ed25519",
      notes: "Session cache",
    },
    {
      id: "host-aws-worker",
      revision: 1,
      label: "batch-worker-1",
      hostname: "ec2-3-120-14-9.eu-central-1.compute.amazonaws.com",
      port: 22,
      username: "ec2-user",
      groupId: "grp-staging",
      tags: ["aws", "docker"],
      environment: "staging",
      credentialId: "cred-ed25519",
      notes: "Spot instance for nightly jobs",
    },
    {
      id: "host-router",
      revision: 1,
      label: "edge-router",
      hostname: "10.24.0.1",
      port: 22,
      username: "admin",
      groupId: null,
      tags: ["network"],
      environment: "none",
      credentialId: null,
      notes: null,
      icon: "router",
    },
    {
      id: "host-switch",
      revision: 1,
      label: "core-switch",
      hostname: "10.24.0.2",
      port: 22,
      username: "admin",
      groupId: null,
      tags: ["network"],
      environment: "none",
      credentialId: null,
      notes: null,
      icon: "switch-l3",
      uplink: "host-router",
      uplinkPort: "lan1",
    },
    {
      id: "host-ap",
      revision: 1,
      label: "ap-office",
      hostname: "10.24.0.3",
      port: 22,
      username: "admin",
      groupId: null,
      tags: ["network"],
      environment: "none",
      credentialId: null,
      notes: null,
      icon: "access-point",
      uplink: "host-switch",
      uplinkPort: "Gi1/0/12",
    },
    {
      id: "host-pve",
      revision: 1,
      uplink: "host-switch",
      uplinkPort: "Gi1/0/1",
      label: "pve-01",
      hostname: "192.168.1.10",
      port: 22,
      username: "root",
      groupId: "grp-home",
      tags: ["proxmox", "debian"],
      environment: "none",
      credentialId: "cred-agent",
      notes: "Proxmox VE hypervisor",
    },
    {
      id: "host-nas",
      revision: 1,
      uplink: "host-switch",
      uplinkPort: "Gi1/0/2",
      label: "nas",
      hostname: "192.168.1.20",
      port: 22,
      username: "admin",
      groupId: "grp-home",
      tags: ["truenas", "zfs"],
      environment: "none",
      credentialId: "cred-agent",
      notes: "ZFS pool, SMB shares",
    },
    {
      id: "host-pi",
      revision: 1,
      uplink: "host-switch",
      uplinkPort: "Gi1/0/10",
      label: "pihole-garage",
      hostname: "192.168.1.53",
      port: 22,
      username: "pi",
      groupId: "grp-home",
      tags: ["rpi", "dns"],
      environment: "none",
      credentialId: "cred-agent",
      notes: "Pi-hole DNS",
    },
    {
      id: "host-mac",
      revision: 1,
      uplink: "host-ap",
      label: "studio-mini",
      hostname: "studio.local",
      port: 22,
      username: "dev",
      groupId: "grp-home",
      tags: ["macos"],
      environment: "none",
      credentialId: "cred-agent",
      notes: "Mac Studio for iOS builds",
    },
    {
      id: "host-win",
      revision: 1,
      label: "gaming-pc",
      hostname: "192.168.1.31",
      port: 22,
      username: "dev",
      groupId: "grp-home",
      tags: ["windows", "wsl"],
      environment: "none",
      credentialId: "cred-agent",
      notes: "OpenSSH Server on Windows 11",
    },
  ];
  private snippets: SnippetSummary[] = [
    {
      id: "snip-1",
      revision: 1,
      label: "Tail systemd service logs",
      command: "journalctl -u {{service}} -n {{lines}} -f",
      description: "Stream live journald output",
      tags: ["ops", "systemd"],
      autoExecute: false,
      placeholders: ["service", "lines"],
    },
    {
      id: "snip-2",
      revision: 1,
      label: "Docker container shell",
      command: "docker exec -it {{container}} /bin/sh",
      description: "Attach interactive shell",
      tags: ["docker"],
      autoExecute: false,
      placeholders: ["container"],
    },
    {
      id: "snip-3",
      revision: 1,
      label: "Quick disk & memory snapshot",
      command: "df -h / && free -h && uptime",
      description: "Instant health check",
      tags: ["health"],
      autoExecute: true,
      placeholders: [],
    },
  ];
  private tunnels: TunnelSummary[] = [
    {
      id: "tun-pg",
      revision: 1,
      label: "Prod Postgres Forward",
      hostId: "host-prod-pg",
      summary: "-L 127.0.0.1:5432 -> 10.24.1.8:5432",
      autoStart: true,
    },
    {
      id: "tun-socks",
      revision: 1,
      label: "EU VPC SOCKS5 Proxy",
      hostId: "host-bastion",
      summary: "-D 127.0.0.1:1080 (SOCKS5)",
      autoStart: false,
    },
  ];
  private runningTunnels: ActiveTunnel[] = [
    {
      tunnelId: "tun-pg",
      boundAddr: "127.0.0.1:5432",
      remoteBoundPort: null,
      activeConnections: 3,
      totalConnections: 42,
      bytesTx: 184320,
      bytesRx: 2941952,
    },
  ];
  private sessionListeners = new Map<string, (ev: TerminalEvent) => void>();
  private decoder = new TextDecoder();
  private shells = new Map<string, DemoShell>();

  async vaultStatus(): Promise<VaultStatus> {
    return {
      exists: true,
      unlocked: this.unlocked,
      vaultId: "01945f2c-demo-7000-8000-000000000001",
      vaultName: "Production & Homelab",
      keychainEnabled: true,
    };
  }
  async createVault(name: string): Promise<{ recoveryKey: string; status: VaultStatus }> {
    this.unlocked = true;
    return {
      recoveryKey: "DEMO-0000-0000-0000-0000-0000-0000",
      status: { ...(await this.vaultStatus()), vaultName: name },
    };
  }
  async unlockVault(): Promise<VaultStatus> {
    this.unlocked = true;
    return this.vaultStatus();
  }
  async unlockWithRecovery(): Promise<VaultStatus> {
    this.unlocked = true;
    return this.vaultStatus();
  }
  async lockVault(): Promise<VaultStatus> {
    this.unlocked = false;
    return this.vaultStatus();
  }
  async changeMasterPassword(): Promise<void> {}
  async renewRecoveryKey(): Promise<string> {
    return "DEMO-1111-1111-1111-1111-1111-1111";
  }
  async touchActivity(): Promise<void> {}
  async listHosts(): Promise<HostSummary[]> {
    return [...this.hosts];
  }
  async saveHost(input: HostInput): Promise<HostSummary> {
    const h: HostSummary = {
      ...input,
      id: input.id ?? `host-${this.hosts.length + 1}`,
      revision: nextRevision(this.hosts, input),
      shouldConfirmMultilinePaste: input.confirmMultilinePaste ?? isProtected(input.environment),
    };
    this.hosts = put(this.hosts, h);
    return h;
  }
  async placeHost(id: string, revision: number, uplink: string | null, uplinkPort: string | null) {
    const old = this.hosts.find((h) => h.id === id);
    if (!old) throw new Error("host not found");
    const next = nextRevision(this.hosts, { id, revision });
    const saved: HostSummary = { ...old, revision: next, uplink, uplinkPort };
    this.hosts = put(this.hosts, saved);
    return saved;
  }
  async neighbours(): Promise<Neighbour[]> {
    return [
      {
        name: "core-switch",
        addresses: ["10.24.0.2"],
        port: "Gi1/0/3",
        interface: "eno1",
        forwards: true,
        hostId: this.hosts.find((h) => h.label === "core-switch")?.id ?? null,
      },
    ];
  }
  async deleteHost(id: string): Promise<void> {
    this.hosts = this.hosts.filter((h) => h.id !== id);
  }
  private groups: GroupSummary[] = [
    {
      id: "grp-prod",
      revision: 1,
      label: "Production",
      parentId: null,
      username: null,
      credentialId: null,
      jumpHosts: [],
    },
    {
      id: "grp-staging",
      revision: 1,
      label: "Staging",
      parentId: null,
      username: null,
      credentialId: null,
      jumpHosts: [],
    },
    {
      id: "grp-dev",
      revision: 1,
      label: "Development",
      parentId: null,
      username: null,
      credentialId: null,
      jumpHosts: [],
    },
    {
      id: "grp-home",
      revision: 1,
      label: "Homelab",
      parentId: null,
      username: null,
      credentialId: null,
      jumpHosts: [],
    },
  ];

  async listGroups(): Promise<GroupSummary[]> {
    return [...this.groups];
  }

  async saveGroup(input: GroupInput): Promise<GroupSummary> {
    const saved: GroupSummary = {
      ...input,
      id: input.id ?? `grp-${this.groups.length + 1}`,
      revision: nextRevision(this.groups, input),
      parentId: null,
    };
    this.groups = put(this.groups, saved);
    return saved;
  }

  async deleteGroup(id: string): Promise<void> {
    this.groups = this.groups.filter((g) => g.id !== id);
  }
  private credentials: CredentialSummary[] = [
    {
      id: "cred-ed25519",
      revision: 1,
      label: "ops-ed25519 (Hardware)",
      username: "deploy",
      method: "private_key",
    },
    {
      id: "cred-agent",
      revision: 1,
      label: "Built-in Vault Agent",
      username: "ops",
      method: "agent",
    },
  ];
  async listCredentials(): Promise<CredentialSummary[]> {
    return [...this.credentials];
  }
  async updateCredential(
    id: string,
    revision: number,
    label: string,
    username: string | null,
    secret: NewCredentialInput | null,
  ): Promise<CredentialSummary> {
    const old = this.credentials.find((c) => c.id === id);
    if (!old) throw new Error("credential not found");
    const next = {
      ...old,
      revision: nextRevision([old], { id, revision }),
      label,
      username,
      method: secret?.method ?? old.method,
    };
    this.credentials = this.credentials.map((c) => (c.id === id ? next : c));
    return next;
  }
  async deleteCredential(id: string): Promise<void> {
    this.credentials = this.credentials.filter((c) => c.id !== id);
  }
  async createCredential(input: NewCredentialInput): Promise<CredentialSummary> {
    const made = {
      id: `cred-${Date.now()}`,
      revision: 1,
      label: input.label,
      username: input.username,
      method: input.method,
    };
    this.credentials = [...this.credentials, made];
    return made;
  }
  async listKnownHosts(): Promise<KnownHostSummary[]> {
    return [
      {
        id: "kh-1",
        pattern: "10.24.0.14",
        port: 22,
        algorithm: "ssh-ed25519",
        fingerprint: "SHA256:demo-fingerprint-preview-only-0001",
        marker: "trusted",
      },
    ];
  }
  async trustHostKey(): Promise<void> {}
  async takeAnnouncedKeys(): Promise<void> {}
  async removeKnownHost(): Promise<void> {}
  async runCommand(sessionId: string, command: string) {
    await new Promise((r) => setTimeout(r, 300 + Math.random() * 500));
    const odd = sessionId.includes("nas") || sessionId.includes("db");
    const known: Record<string, string> = {
      "df -h /": `Filesystem  Size  Used Avail Use% Mounted on\n/dev/sda1    40G   ${odd ? "37G  1.1G  97" : "12G   26G  32"}% /`,
      uptime: " 14:02:11 up 41 days,  load average: 0.08, 0.05, 0.01",
    };
    const output =
      (command.trim().startsWith("df -h /") ? known["df -h /"] : known[command.trim()]) ??
      `${command.trim().split(/\s+/)[0]}: done`;
    return { output, errors: "", status: 0 };
  }
  async detectOs() {
    return null;
  }
  async editRemote(_: string, _path: string, onEvent: (e: { type: "saved" }) => void) {
    setTimeout(() => onEvent({ type: "saved" }), 2500);
  }
  async choosePath(what: WantedPath) {
    return what === "sync_folder" ? "/home/demo/Sync/vault" : "/home/demo/acorn-backup.age";
  }
  async otherAppFiles() {
    return ["/home/demo/Downloads/putty-sessions.reg", "/home/demo/Downloads/termius.csv"];
  }
  async otherAppRead(path: string) {
    return {
      source: path.endsWith(".reg") ? "PuTTY" : "a table",
      hosts: [
        { name: "mail", address: "mail.example.com", port: 22, username: "root" },
        { name: "backup-nas", address: "10.0.4.12", port: 2222, username: "admin" },
      ],
      alreadyThere: 1,
      skipped: ["old-switch: uses telnet, not SSH"],
      secretsIgnored: 1,
    };
  }
  async otherAppImport() {
    return 2;
  }
  async importKeyFiles() {
    return { keysImported: 0, skipped: [] };
  }
  async networkDevices() {
    const device = { network: "Tailscale", os: "linux", online: true, known: false };
    return {
      networks: ["Tailscale"],
      problems: [],
      devices: [
        { ...device, name: "media-box", address: "media-box.tail1.ts.net" },
        { ...device, name: "nas", address: "nas.tail1.ts.net", known: true },
        { ...device, name: "old-laptop", address: "100.64.0.7", os: "windows", online: false },
      ],
    };
  }
  async networkImport(addresses: string[]) {
    return addresses.length;
  }
  async importOpenSshDefaults(): Promise<ImportReport> {
    return { hostsImported: 5, knownHostsImported: 12, warnings: [] };
  }

  async connectHost(
    hostId: string,
    _cols: number,
    _rows: number,
    onEvent: (event: TerminalEvent) => void,
  ): Promise<ConnectResult> {
    const host = this.hosts.find((h) => h.id === hostId);
    // Feel like a real network: a hop through a jump host costs a round trip.
    await new Promise((r) => setTimeout(r, host?.jumpHosts?.length ? 1100 : 650));
    if (host?.tags.includes("windows")) {
      // The gaming PC is asleep, which is what the failure screen is for.
      return {
        status: "error",
        message: `connect to ${host.hostname}:${host.port} timed out after 10 s`,
      };
    }
    const sid = `demo-sess-${hostId}-${Date.now()}`;
    this.sessionListeners.set(sid, onEvent);
    this.shells.set(
      sid,
      new DemoShell(
        { user: host?.username ?? "user", host: host?.label ?? "host" },
        "\x1b[38;5;114m╰─❯\x1b[0m ",
        () =>
          setTimeout(() => {
            onEvent({ type: "exit", code: 0 });
            onEvent({ type: "closed", reason: "The shell ended." });
          }),
      ),
    );
    if (host?.label === "nas")
      setTimeout(
        () =>
          onEvent({
            type: "host_keys_announced",
            id: "demo",
            hostname: host.hostname,
            new: [
              {
                algorithm: "ssh-ed25519",
                fingerprint: "SHA256:Zk3mQ0r7vN2hYt5uWx8aBc1dEf4gHi6jKl9mNo0pQrs",
              },
            ],
            gone: [],
          }),
        4000,
      );
    const enc = new TextEncoder();
    const banner =
      host?.environment === "prod"
        ? `\x1b[38;5;203m╭─ ⚠ PROD  \x1b[1m${host.username}@${host.label}\x1b[0m \x1b[38;5;244m${host.jumpHosts?.length ? "via ProxyJump bastion-edge · " : ""}strict-KEX · mlkem768x25519 · 11ms\x1b[0m\r\n` +
          `\x1b[38;5;114m╰─❯\x1b[0m systemctl status acorn-api --no-pager -n 4\r\n` +
          `\x1b[32m●\x1b[0m acorn-api.service - Acorn Edge API Gateway\r\n` +
          `     Active: \x1b[1;32mactive (running)\x1b[0m since Fri 2026-12-12 04:12:08 UTC; 21h ago\r\n` +
          `     Memory: \x1b[36m14.2M\x1b[0m (max: 256.0M) · CPU: 1.8% · Uptime: 99.998%\r\n` +
          `   \x1b[38;5;111m[INFO]\x1b[0m TLS 1.3 + HTTP/3 listening on :443 (0 errors, p99=4.2ms)\r\n` +
          `\x1b[38;5;114m╰─❯\x1b[0m `
        : `\x1b[38;5;117m╭─ 🚀 \x1b[1m${host?.username ?? "user"}@${host?.label ?? "host"}\x1b[0m \x1b[38;5;244m· ssh-ed25519 · curve25519-sha256 · 4ms\x1b[0m\r\n` +
          `\x1b[38;5;114m╰─❯\x1b[0m cargo test --workspace --locked\r\n` +
          `   \x1b[1;32mFinished\x1b[0m test profile [unoptimized + debuginfo] target(s) in 0.84s\r\n` +
          `   \x1b[1;32mSummary\x1b[0m [8.62s] \x1b[1m146 tests run: 146 passed\x1b[0m, 0 failed · gitleaks: 0 leaks\r\n` +
          `\x1b[38;5;114m╰─❯\x1b[0m `;
    setTimeout(() => {
      onEvent({ type: "data", bytes: enc.encode(banner) });
    }, 30);
    return {
      status: "connected",
      sessionId: sid,
      hostFingerprint: "SHA256:demo-fingerprint-preview-only-0001",
      safety: {
        keyExchange: "mlkem768x25519-sha256",
        quantumSafe: true,
        cipher: "chacha20-poly1305@openssh.com",
        hostKey: "ssh-ed25519",
        strict: true,
      },
    };
  }

  async quickConnect(
    target: string,
    cols: number,
    rows: number,
    onEvent: (event: TerminalEvent) => void,
  ): Promise<ConnectResult> {
    return this.connectHost(this.hosts[0]?.id ?? target, cols, rows, onEvent);
  }

  async respondAuthPrompt(): Promise<void> {}
  async terminalWrite(sessionId: string, data: Uint8Array): Promise<void> {
    const fn = this.sessionListeners.get(sessionId);
    const answer = this.shells.get(sessionId)?.feed(this.decoder.decode(data));
    if (fn && answer) fn({ type: "data", bytes: new TextEncoder().encode(answer) });
  }
  async terminalResize(): Promise<void> {}
  async disconnectSession(sessionId: string): Promise<void> {
    this.sessionListeners.delete(sessionId);
    this.shells.delete(sessionId);
  }

  async editsUnsent(): Promise<UnsentCopy[]> {
    return [];
  }
  async listSnippets(): Promise<SnippetSummary[]> {
    return [...this.snippets];
  }
  async saveSnippet(input: SnippetInput): Promise<SnippetSummary> {
    const s: SnippetSummary = {
      ...input,
      id: input.id ?? `snip-${Date.now()}`,
      revision: nextRevision(this.snippets, input),
      placeholders: [],
    };
    this.snippets = put(this.snippets, s);
    return s;
  }
  async deleteSnippet(id: string): Promise<void> {
    this.snippets = this.snippets.filter((s) => s.id !== id);
  }
  async renderSnippet(id: string, values: Record<string, string>): Promise<string> {
    let cmd = this.snippets.find((s) => s.id === id)?.command ?? "";
    for (const [k, v] of Object.entries(values)) cmd = cmd.replaceAll(`{{${k}}}`, v);
    return cmd;
  }
  async listTunnels(): Promise<TunnelSummary[]> {
    return [...this.tunnels];
  }
  async saveTunnel(input: TunnelInput): Promise<TunnelSummary> {
    const t: TunnelSummary = {
      id: input.id ?? `tun-${Date.now()}`,
      revision: nextRevision(this.tunnels, input),
      label: input.label,
      hostId: input.hostId,
      summary:
        input.mode === "dynamic"
          ? `-D ${input.bindHost}:${input.bindPort}`
          : `-${input.mode === "local" ? "L" : "R"} ${input.bindHost}:${input.bindPort} -> ${input.targetHost}:${input.targetPort}`,
      autoStart: input.autoStart,
    };
    this.tunnels = put(this.tunnels, t);
    return t;
  }
  async deleteTunnel(id: string): Promise<void> {
    this.tunnels = this.tunnels.filter((t) => t.id !== id);
  }
  async startTunnel(tunnelId: string): Promise<ActiveTunnel> {
    const a: ActiveTunnel = {
      tunnelId,
      boundAddr: "127.0.0.1:1080",
      remoteBoundPort: null,
      activeConnections: 1,
      totalConnections: 1,
      bytesTx: 4096,
      bytesRx: 16384,
    };
    this.runningTunnels = [...this.runningTunnels.filter((t) => t.tunnelId !== tunnelId), a];
    return a;
  }
  async stopTunnel(tunnelId: string): Promise<void> {
    this.runningTunnels = this.runningTunnels.filter((t) => t.tunnelId !== tunnelId);
  }
  async activeTunnels(): Promise<ActiveTunnel[]> {
    return [...this.runningTunnels];
  }
  async sftpListDir(): Promise<[string, RemoteEntry[]]> {
    return [
      "/srv/acorn-api",
      [
        {
          name: "config",
          path: "/srv/acorn-api/config",
          is_dir: true,
          size: 4096,
          permissions: 0o755,
        },
        {
          name: "releases",
          path: "/srv/acorn-api/releases",
          is_dir: true,
          size: 4096,
          permissions: 0o755,
        },
        {
          name: "acorn-api.toml",
          path: "/srv/acorn-api/acorn-api.toml",
          is_dir: false,
          size: 2418,
          permissions: 0o600,
        },
        {
          name: "systemd.service",
          path: "/srv/acorn-api/systemd.service",
          is_dir: false,
          size: 1120,
          permissions: 0o644,
        },
        {
          name: "metrics-2026-12.log",
          path: "/srv/acorn-api/metrics-2026-12.log",
          is_dir: false,
          size: 482910,
          permissions: 0o644,
        },
      ],
    ];
  }
  async localListDir(): Promise<[string, string | null, RemoteEntry[]]> {
    const entry = (name: string, is_dir: boolean, size: number): RemoteEntry => ({
      name,
      path: `/home/ops/${name}`,
      is_dir,
      size,
      permissions: 0,
    });
    return [
      "/home/ops",
      "/home",
      [
        entry("deploy", true, 0),
        entry("notes.md", false, 1893),
        entry("acorn-api.toml", false, 2418),
      ],
    ];
  }
  async sftpTransfer(
    _sessionId: string,
    direction: "upload" | "download",
    local_path: string,
    remote_path: string,
  ): Promise<TransferJob> {
    return {
      id: `tx-${Date.now()}`,
      direction,
      local_path,
      remote_path,
      bytes_transferred: 2418,
      total_bytes: 2418,
      state: { state: "completed" },
    };
  }
  async sftpCopyBetween(
    _fromSession: string,
    local_path: string,
    _sessionId: string,
    remote_path: string,
  ): Promise<TransferJob> {
    return {
      id: `tx-${Date.now()}`,
      direction: "between",
      local_path,
      remote_path,
      bytes_transferred: 4096,
      total_bytes: 4096,
      state: { state: "completed" },
    };
  }

  async sftpTransfers(): Promise<TransferJob[]> {
    return [
      {
        id: "tx-1",
        direction: "upload",
        local_path: "/home/ops/acorn-api.toml",
        remote_path: "/srv/acorn-api/acorn-api.toml",
        bytes_transferred: 2418,
        total_bytes: 2418,
        state: { state: "completed" },
      },
    ];
  }
  async listThemes(): Promise<ThemePreset[]> {
    return DEMO_THEMES;
  }
  async importTheme(name: string): Promise<[TerminalTheme, ContrastAudit]> {
    const t = { ...DEMO_THEMES[0].terminal, name };
    return [t, { ratio: 11.4, meets_aa: true, meets_aaa: true, warning: null }];
  }
  async autoFixThemeContrast(theme: TerminalTheme): Promise<[TerminalTheme, ContrastAudit]> {
    return [theme, { ratio: 7.2, meets_aa: true, meets_aaa: true, warning: null }];
  }
  async systemFonts(): Promise<SystemFont[]> {
    const mono = ["Cascadia Code", "Fira Code", "Hack Nerd Font", "Iosevka", "JetBrains Mono"];
    const sans = ["Cantarell", "IBM Plex Sans", "Inter", "Noto Sans"];
    return [
      ...mono.map((family) => ({ family, monospace: true })),
      ...sans.map((family) => ({ family, monospace: false })),
    ];
  }
  async detectTerminals(): Promise<DetectedBackend[]> {
    return [
      { id: "kitty", label: "Kitty", note: "New tabs in one Kitty window", available: true },
      { id: "ghostty", label: "Ghostty", note: "New window each time", available: true },
      { id: "wezterm", label: "WezTerm", note: "New tab if WezTerm is running", available: false },
      { id: "tmux", label: "tmux", note: "New window in your running tmux", available: true },
    ];
  }
  async readExtension(text: string): Promise<Extension> {
    return JSON.parse(text) as Extension;
  }
  async extensionCommand(command: string, values: Record<string, string>): Promise<string> {
    return command.replace(/\{\{([a-z][a-z0-9_]*)\}\}/g, (_, k: string) => `'${values[k]}'`);
  }
  async runExtension(_sessionId: string, command: string): Promise<ExtensionOutput> {
    const hit = Object.entries(DEMO_LISTS).find(([k]) => command.startsWith(k));
    return { rows: hit?.[1] ?? [], text: "", error: null };
  }
  async exportSshConfig(): Promise<string> {
    return (
      "# Exported OpenSSH configuration (zero secrets)\n" +
      "Host bastion-edge\n    HostName bastion.acorn.internal\n    User ops\n    Port 2222\n\n" +
      "Host prod-api-eu1\n    HostName 10.24.0.14\n    User deploy\n    ProxyJump bastion-edge\n"
    );
  }
  /** Ids of hosts that still have a password. */
  private demoPasswords = this.hosts.filter((h) => /^(nas|pihole)/.test(h.label)).map((h) => h.id);
  async hostToKey(hostId: string, onEvent: (e: TerminalEvent) => void): Promise<ToKeyResult> {
    for (const step of ["installed", "proven"] as const) {
      await new Promise((r) => setTimeout(r, 600));
      onEvent({ type: "step", step });
    }
    this.demoPasswords = this.demoPasswords.filter((h) => h !== hostId);
    return { status: "switched" };
  }
  async auditVaultHealth() {
    return {
      findings: [
        {
          severity: "info" as const,
          message: "All 5 hosts use strict host-key verification and zero agent forwarding.",
        },
        ...this.demoPasswords.map((h) => ({
          severity: "info" as const,
          kind: "signs_in_with_password",
          item_id: h,
          item_label: this.hosts.find((x) => x.id === h)?.label ?? h,
          message: "Signs in with a saved password.",
        })),
      ],
    };
  }
  async setAutoLock(): Promise<void> {}
  async agentStatus(): Promise<AgentStatus> {
    return {
      running: this.agentRunning,
      socketPath: this.agentRunning ? "/run/user/1000/acorn/ssh-agent.sock" : null,
      loadedKeys: this.agentRunning ? 2 : 0,
    };
  }
  async agentStart(): Promise<AgentStatus> {
    this.agentRunning = true;
    return this.agentStatus();
  }
  async agentStop(): Promise<AgentStatus> {
    this.agentRunning = false;
    return this.agentStatus();
  }
  syncServerNow(): Promise<SyncResult> {
    return this.syncFolderNow();
  }
  async syncComputers(): Promise<SyncComputer[]> {
    const ago = (hours: number) => Date.now() - hours * 3_600_000;
    return [
      { name: "laptop", wroteAt: ago(0), isThis: true },
      { name: "office-pc", wroteAt: ago(2), isThis: false },
      { name: "old-laptop", wroteAt: ago(24 * 120), isThis: false },
    ];
  }
  async syncFolderNow(): Promise<SyncResult> {
    return {
      older: false,
      sent: 2,
      received: 0,
      conflicts: 0,
      ignoredFiles: 0,
      damagedFiles: [],
      passwordChanged: false,
      recoveryChanged: false,
      notWritten: null,
    };
  }
}

/**
 * Give the browser preview a lived-in look on first visit: a few host colours
 * and last-connected times. Never overwrites prefs the visitor already has.
 */
export function seedDemoUiPrefs(storage: Storage | undefined = globalThis.localStorage): void {
  try {
    if (!storage || storage.getItem(UI_PREFS_STORAGE_KEY)) return;
    const now = Date.now();
    const min = 60_000;
    storage.setItem(
      UI_PREFS_STORAGE_KEY,
      JSON.stringify({
        hostsLayout: "list",
        recentHostIds: ["host-dev-rust", "host-prod-api", "host-staging-k8s"],
        hostColors: { "host-dev-rust": "teal", "host-pve": "violet", "host-nas": "blue" },
        lastConnected: {
          "host-dev-rust": now - 4 * min,
          "host-prod-api": now - 3 * 60 * min,
          "host-staging-k8s": now - 26 * 60 * min,
          "host-bastion": now - 3 * 60 * min,
          "host-pve": now - 5 * 24 * 60 * min,
          "host-nas": now - 9 * 24 * 60 * min,
          "host-prod-pg": now - 40 * 24 * 60 * min,
        },
      }),
    );
  } catch {
    // Storage blocked: the preview just starts plain.
  }
}
