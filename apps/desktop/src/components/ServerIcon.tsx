import {
  Activity,
  Antenna,
  Archive,
  BatteryCharging,
  Bot,
  Boxes,
  BrickWall,
  Building2,
  Cctv,
  CircuitBoard,
  Cloud,
  Container,
  Cpu,
  Database,
  EthernetPort,
  Factory,
  FlaskConical,
  Gamepad2,
  Globe,
  Hammer,
  HardDrive,
  House,
  Laptop,
  type LucideIcon,
  Mail,
  Monitor,
  Network,
  Phone,
  PlugZap,
  Printer,
  RadioTower,
  SatelliteDish,
  Server,
  ShieldCheck,
  Signpost,
  Smartphone,
  SquareTerminal,
  Thermometer,
  Tv,
  Users,
  Waypoints,
  Zap,
} from "lucide-react";
import { type CSSProperties, createContext, useContext } from "react";
import { type HostMark, inferHostVisual, readableOn, TILE_BG } from "../lib/hostIcon";
import type { HostSummary } from "../types";

const GLYPHS: Record<string, LucideIcon> = {
  firewall: BrickWall,
  vpn: Waypoints,
  modem: EthernetPort,
  "wireless-bridge": Antenna,
  "cell-gateway": RadioTower,
  satellite: SatelliteDish,
  network: Network,
  "console-server": SquareTerminal,
  ups: BatteryCharging,
  pdu: PlugZap,
  camera: Cctv,
  printer: Printer,
  phone: Phone,
  sensor: Thermometer,
  plc: Factory,
  board: CircuitBoard,
  workstation: Monitor,
  laptop: Laptop,
  mobile: Smartphone,
  tv: Tv,
  console: Gamepad2,
  robot: Bot,
  server: Server,
  bastion: ShieldCheck,
  database: Database,
  cache: Zap,
  container: Container,
  cluster: Boxes,
  storage: HardDrive,
  backup: Archive,
  web: Globe,
  mail: Mail,
  dns: Signpost,
  directory: Users,
  monitoring: Activity,
  build: Hammer,
  lab: FlaskConical,
  gpu: Cpu,
  home: House,
  office: Building2,
  cloud: Cloud,
};

/**
 * Drawn here, as network diagrams draw them, because Lucide has no such signs: the router is
 * round with arrows in and out, switches are boxes, and the one that routes has arrows both ways.
 */
const DRAWN: Record<string, string> = {
  router:
    "M12 2.5a9.5 9.5 0 1 0 0 19 9.5 9.5 0 0 0 0-19M5 12h4.5M7.7 10.2 9.5 12l-1.8 1.8M19 12h-4.5M16.3 10.2 14.5 12l1.8 1.8M12 9.8V5M10.2 6.8 12 5l1.8 1.8M12 14.2V19M10.2 17.2 12 19l1.8-1.8",
  switch:
    "M4.5 4.5h15a2 2 0 0 1 2 2v11a2 2 0 0 1-2 2h-15a2 2 0 0 1-2-2v-11a2 2 0 0 1 2-2M6 9.5h11.5M15.3 7.3l2.2 2.2-2.2 2.2M18 14.5H6.5M8.7 12.3l-2.2 2.2 2.2 2.2",
  "switch-l3":
    "M4.5 2.5h15a2 2 0 0 1 2 2v15a2 2 0 0 1-2 2h-15a2 2 0 0 1-2-2v-15a2 2 0 0 1 2-2M10 10 6 6M6 9V6h3M14 10l4-4M15 6h3v3M10 14l-4 4M6 15v3h3M14 14l4 4M18 15v3h-3",
  "access-point":
    "M5 15h14a2.5 2.5 0 0 1 0 5H5a2.5 2.5 0 0 1 0-5M12 17.5h.01M8.8 11.2a4.6 4.6 0 0 1 6.4 0M5.6 7.6a9.2 9.2 0 0 1 12.8 0",
  "load-balancer":
    "M5 9.8a2.2 2.2 0 1 0 0 4.4 2.2 2.2 0 0 0 0-4.4M7.2 12H21M18.8 9.8 21 12l-2.2 2.2M7 10.8 16.5 5M13.4 4.6l3.1.4-.6 3M7 13.2l9.5 5.8M13.4 19.4l3.1-.4-.6-3",
  "patch-panel":
    "M4 6.5h16a2 2 0 0 1 2 2v7a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2v-7a2 2 0 0 1 2-2M6.5 10.5v3M10.2 10.5v3M13.8 10.5v3M17.5 10.5v3",
  rack: "M6 2h12a2 2 0 0 1 2 2v16a2 2 0 0 1-2 2H6a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2M4 8.7h16M4 15.3h16M8 5.4h.01M8 12h.01M8 18.6h.01M12 5.4h4M12 12h4M12 18.6h4",
};

/** Four-pane window mark, drawn here because Simple Icons no longer ships it. */
const WINDOWS =
  "M2 4.5 10.5 3.3v8.1H2zm9.5-1.3L22 1.8v9.6H11.5zM2 12.6h8.5v8.1L2 19.5zm9.5 0H22v9.6l-10.5-1.4z";

const SIZES = { xs: 16, sm: 22, md: 32, lg: 40 } as const;

function brandVars(hex: string): CSSProperties {
  return {
    "--brand": hex,
    "--brand-on-dark": readableOn(hex, TILE_BG.dark),
    "--brand-on-light": readableOn(hex, TILE_BG.light),
  } as CSSProperties;
}

function Mark({ mark, size }: { mark: HostMark; size: number }) {
  const filled = mark.path ?? (mark.id === "windows" ? WINDOWS : null);
  if (filled)
    return (
      <svg viewBox="0 0 24 24" width={size} height={size} fill="currentColor" aria-hidden="true">
        <path d={filled} />
      </svg>
    );
  const drawn = DRAWN[mark.id];
  if (drawn)
    return (
      <svg
        viewBox="0 0 24 24"
        width={size}
        height={size}
        fill="none"
        stroke="currentColor"
        strokeWidth={1.8}
        strokeLinecap="round"
        strokeLinejoin="round"
        aria-hidden="true"
      >
        <path d={drawn} />
      </svg>
    );
  const Icon = GLYPHS[mark.like ?? mark.id] ?? Server;
  return <Icon size={size} strokeWidth={1.8} aria-hidden="true" />;
}

/** One icon by itself, for choosing. */
export function MarkTile({ mark }: { mark: HostMark }) {
  return (
    <span
      className="server-icon server-icon-md"
      style={brandVars(mark.hex)}
      data-icon={mark.id}
      aria-hidden="true"
    >
      <Mark mark={mark} size={18} />
    </span>
  );
}

/** Host id -> the image the user chose for it. */
export const HostIcons = createContext<ReadonlyMap<string, string>>(new Map());

interface Props {
  host: Pick<HostSummary, "tags" | "label" | "hostname" | "username" | "os" | "icon"> & {
    id?: string;
  };
  /** Overrides the saved choice: an image, or null for the automatic icon. */
  iconUrl?: string | null;
  size?: keyof typeof SIZES;
}

/**
 * Host identity tile: the service or OS logo in its brand colour, with the OS
 * (or cloud) as a corner badge when both are known.
 */
export function ServerIcon({ host, iconUrl, size = "md" }: Props) {
  const saved = useContext(HostIcons).get(host.id ?? "");
  const url = iconUrl === undefined ? saved : iconUrl;
  if (url) {
    return (
      <span
        className={`server-icon server-icon-${size} is-custom`}
        data-tile={host.id}
        aria-hidden="true"
      >
        <img src={url} alt="" />
      </span>
    );
  }
  const { primary, badge } = inferHostVisual(host);
  const px = SIZES[size];
  const glyphPx = Math.round(px * (size === "xs" ? 0.72 : 0.56));
  const title = badge ? `${primary.name} on ${badge.name}` : primary.name;
  return (
    <span
      className={`server-icon server-icon-${size}`}
      style={brandVars(primary.hex)}
      data-tile={host.id}
      data-icon={primary.id}
      title={title}
      aria-hidden="true"
    >
      <Mark mark={primary} size={glyphPx} />
      {badge && size !== "xs" && size !== "sm" && (
        <span className="server-icon-badge" style={brandVars(badge.hex)}>
          <Mark mark={badge} size={Math.round(px * 0.3)} />
        </span>
      )}
    </span>
  );
}
