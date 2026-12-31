import {
  type SimpleIcon,
  siAdguard,
  siAkamai,
  siAlibabacloud,
  siAlmalinux,
  siAlpinelinux,
  siAndroid,
  siAnsible,
  siApache,
  siApachecassandra,
  siApachekafka,
  siApple,
  siArchlinux,
  siArduino,
  siAsus,
  siAuthentik,
  siCaddy,
  siCentos,
  siCeph,
  siCisco,
  siClickhouse,
  siCloudflare,
  siCockroachlabs,
  siConsul,
  siDebian,
  siDell,
  siDigitalocean,
  siDiscourse,
  siDocker,
  siEclipsemosquitto,
  siElasticsearch,
  siEmby,
  siEndeavouros,
  siEspressif,
  siEtcd,
  siFedora,
  siFlydotio,
  siForgejo,
  siFortinet,
  siFreebsd,
  siFrigate,
  siGentoo,
  siGhost,
  siGitea,
  siGitlab,
  siGo,
  siGooglecloud,
  siGrafana,
  siHaproxy,
  siHetzner,
  siHomeassistant,
  siHp,
  siHuawei,
  siImmich,
  siInfluxdb,
  siJellyfin,
  siJenkins,
  siJunipernetworks,
  siK3s,
  siKalilinux,
  siKeycloak,
  siKubernetes,
  siLenovo,
  siLinux,
  siLinuxmint,
  siManjaro,
  siMariadb,
  siMatrix,
  siMattermost,
  siMikrotik,
  siMinio,
  siMongodb,
  siMysql,
  siNeo4j,
  siNetapp,
  siNetbsd,
  siNetgear,
  siNextcloud,
  siNginx,
  siNixos,
  siNodedotjs,
  siNodered,
  siNomad,
  siNutanix,
  siNvidia,
  siOctoprint,
  siOllama,
  siOpenbsd,
  siOpenmediavault,
  siOpenstack,
  siOpensuse,
  siOpentelemetry,
  siOpenvpn,
  siOpenwrt,
  siOpnsense,
  siOvh,
  siPaloaltonetworks,
  siPfsense,
  siPhp,
  siPihole,
  siPlex,
  siPodman,
  siPopos,
  siPortainer,
  siPostgresql,
  siPrometheus,
  siProxmox,
  siPython,
  siQbittorrent,
  siQemu,
  siQnap,
  siRabbitmq,
  siRancher,
  siRaspberrypi,
  siRedhat,
  siRedis,
  siRockylinux,
  siScaleway,
  siSentry,
  siSlackware,
  siSplunk,
  siSqlite,
  siSynology,
  siTailscale,
  siTalos,
  siTerraform,
  siTplink,
  siTraefikproxy,
  siTruenas,
  siUbiquiti,
  siUbuntu,
  siUnraid,
  siUptimekuma,
  siVault,
  siVaultwarden,
  siVictoriametrics,
  siVmware,
  siVoidlinux,
  siVultr,
  siWireguard,
  siWordpress,
  siZerotier,
} from "simple-icons";
import type { HostSummary } from "../types";

/**
 * What a host *is*: the icon chosen for it, or one inferred from its tags, label and hostname
 * (tags win).
 *
 * The service or role defines the icon and the system becomes a small badge: a Postgres box on
 * Ubuntu shows the elephant with an Ubuntu badge. Brand marks come from Simple Icons (CC0).
 * What it doesn't carry (Windows, AWS, Azure) and things without a brand get a drawn glyph.
 */
type IconGroup =
  | "Network"
  | "Devices"
  | "Roles"
  | "Systems"
  | "Containers and virtual machines"
  | "Databases and storage"
  | "Apps and services"
  | "Clouds";

interface IconEntry {
  group: IconGroup;
  name: string;
  hex: string;
  /** More words to find it by. */
  words?: string;
  /** Brands have a path. Everything else is drawn by `ServerIcon`, by its id or `like`. */
  path?: string;
  like?: string;
}

export interface HostMark extends IconEntry {
  id: string;
}

export interface HostVisual {
  /** The tile: the most specific identity we know. */
  primary: HostMark;
  /** Small corner badge: the OS (or cloud) when the tile shows a service. */
  badge: HostMark | null;
}

const brand = (group: IconGroup, icon: SimpleIcon, name = icon.title): IconEntry => ({
  group,
  name,
  path: icon.path,
  hex: `#${icon.hex}`,
});
const glyph = (
  group: IconGroup,
  name: string,
  hex: string,
  words: string,
  like?: string,
): IconEntry => ({ group, name, hex, words, like });

/** Every icon there is. The keys are saved in vaults: add, but never rename. */
const ICONS = {
  // Shapes network diagrams use: a round router, a square switch.
  router: glyph("Network", "Router", "#4FB89A", "gateway wan rtr"),
  switch: glyph("Network", "Switch", "#4FB89A", "layer 2 l2 access lan"),
  "switch-l3": glyph("Network", "Layer 3 switch", "#3FA7D6", "l3 core distribution routing"),
  "access-point": glyph("Network", "Access point", "#5B8DEF", "ap wifi wireless wlan"),
  firewall: glyph("Network", "Firewall", "#E5734B", "fw security utm"),
  "load-balancer": glyph("Network", "Load balancer", "#9B7BF0", "lb proxy traffic"),
  vpn: glyph("Network", "VPN gateway", "#3FB27F", "tunnel concentrator"),
  modem: glyph("Network", "Modem", "#4FB89A", "ont fiber dsl cable"),
  "wireless-bridge": glyph("Network", "Wireless bridge", "#5B8DEF", "antenna radio point to point"),
  "cell-gateway": glyph("Network", "Cellular gateway", "#5B8DEF", "lte 4g 5g tower"),
  satellite: glyph("Network", "Satellite link", "#8B9AAE", "dish starlink"),
  "patch-panel": glyph("Network", "Patch panel", "#8B9AAE", "ports cabling"),
  network: glyph("Network", "Network", "#4FB89A", "lan segment"),
  cisco: brand("Network", siCisco),
  junipernetworks: brand("Network", siJunipernetworks),
  mikrotik: brand("Network", siMikrotik),
  ubiquiti: brand("Network", siUbiquiti),
  fortinet: brand("Network", siFortinet),
  paloaltonetworks: brand("Network", siPaloaltonetworks),
  tplink: brand("Network", siTplink),
  netgear: brand("Network", siNetgear),
  huawei: brand("Network", siHuawei),
  openwrt: brand("Network", siOpenwrt),
  pfsense: brand("Network", siPfsense),
  opnsense: brand("Network", siOpnsense),
  openvpn: brand("Network", siOpenvpn),
  wireguard: brand("Network", siWireguard),
  zerotier: brand("Network", siZerotier),
  tailscale: brand("Network", siTailscale),

  "console-server": glyph("Devices", "Console server", "#8B9AAE", "serial oob terminal"),
  ups: glyph("Devices", "UPS", "#3FB27F", "battery power backup"),
  pdu: glyph("Devices", "Power strip", "#E2A03F", "pdu socket outlet"),
  camera: glyph("Devices", "Camera", "#8B9AAE", "cctv nvr video"),
  printer: glyph("Devices", "Printer", "#8B9AAE", "print scanner"),
  phone: glyph("Devices", "VoIP phone", "#3FB27F", "sip pbx telephone asterisk"),
  sensor: glyph("Devices", "Sensor", "#E5734B", "iot temperature climate"),
  plc: glyph("Devices", "Industrial controller", "#E2A03F", "plc scada factory"),
  board: glyph("Devices", "Single-board computer", "#3FB27F", "sbc embedded arm chip"),
  workstation: glyph("Devices", "Workstation", "#5B8DEF", "desktop pc monitor"),
  laptop: glyph("Devices", "Laptop", "#5B8DEF", "notebook"),
  mobile: glyph("Devices", "Phone or tablet", "#5B8DEF", "smartphone termux"),
  tv: glyph("Devices", "TV", "#9B7BF0", "media display screen"),
  console: glyph("Devices", "Game server", "#9B7BF0", "gaming minecraft"),
  robot: glyph("Devices", "Robot", "#E2A03F", "ros automation"),
  raspberrypi: brand("Devices", siRaspberrypi),
  arduino: brand("Devices", siArduino),
  espressif: brand("Devices", siEspressif),
  dell: brand("Devices", siDell),
  hp: brand("Devices", siHp),
  lenovo: brand("Devices", siLenovo),
  asus: brand("Devices", siAsus),

  server: glyph("Roles", "Server", "#8B98A9", "generic host machine"),
  rack: glyph("Roles", "Rack", "#8B98A9", "chassis blade cabinet datacenter"),
  bastion: glyph("Roles", "Bastion", "#E2A03F", "jump host gateway"),
  database: glyph("Roles", "Database", "#5B8DEF", "db sql"),
  cache: glyph("Roles", "Cache", "#E5534B", "memcached memory"),
  container: glyph("Roles", "Container", "#38A3C9", "lxc lxd incus"),
  cluster: glyph("Roles", "Cluster", "#38A3C9", "nodes ha"),
  storage: glyph("Roles", "Storage", "#8B9AAE", "nas san disk zfs"),
  backup: glyph("Roles", "Backup", "#3FB27F", "archive restic borg"),
  web: glyph("Roles", "Web", "#3FB27F", "http site api"),
  mail: glyph("Roles", "Mail", "#5B8DEF", "smtp imap postfix"),
  dns: glyph("Roles", "DNS", "#5B8DEF", "bind resolver names"),
  directory: glyph("Roles", "Directory", "#9B7BF0", "ldap active directory identity"),
  monitoring: glyph("Roles", "Monitoring", "#E5734B", "metrics alerts logs"),
  build: glyph("Roles", "Build server", "#E2A03F", "ci runner deploy"),
  lab: glyph("Roles", "Test machine", "#9B7BF0", "lab staging sandbox"),
  gpu: glyph("Roles", "Compute", "#9B7BF0", "gpu ai ml llm cpu"),
  home: glyph("Roles", "Home", "#E2A03F", "homelab house"),
  office: glyph("Roles", "Office", "#8B9AAE", "branch building site"),

  windows: glyph("Systems", "Windows", "#3A96DD", "microsoft wsl"),
  linux: brand("Systems", siLinux),
  ubuntu: brand("Systems", siUbuntu),
  debian: brand("Systems", siDebian),
  fedora: brand("Systems", siFedora),
  redhat: brand("Systems", siRedhat, "Red Hat"),
  rockylinux: brand("Systems", siRockylinux, "Rocky Linux"),
  almalinux: brand("Systems", siAlmalinux, "AlmaLinux"),
  centos: brand("Systems", siCentos, "CentOS"),
  opensuse: brand("Systems", siOpensuse, "openSUSE"),
  archlinux: brand("Systems", siArchlinux, "Arch Linux"),
  manjaro: brand("Systems", siManjaro),
  endeavouros: brand("Systems", siEndeavouros),
  alpinelinux: brand("Systems", siAlpinelinux, "Alpine"),
  nixos: brand("Systems", siNixos, "NixOS"),
  gentoo: brand("Systems", siGentoo),
  voidlinux: brand("Systems", siVoidlinux, "Void"),
  slackware: brand("Systems", siSlackware),
  linuxmint: brand("Systems", siLinuxmint, "Linux Mint"),
  popos: brand("Systems", siPopos, "Pop!_OS"),
  kalilinux: brand("Systems", siKalilinux, "Kali"),
  talos: brand("Systems", siTalos, "Talos Linux"),
  freebsd: brand("Systems", siFreebsd, "FreeBSD"),
  openbsd: brand("Systems", siOpenbsd, "OpenBSD"),
  netbsd: brand("Systems", siNetbsd),
  apple: brand("Systems", siApple, "macOS"),
  android: brand("Systems", siAndroid),

  docker: brand("Containers and virtual machines", siDocker),
  podman: brand("Containers and virtual machines", siPodman),
  kubernetes: brand("Containers and virtual machines", siKubernetes),
  k3s: brand("Containers and virtual machines", siK3s),
  rancher: brand("Containers and virtual machines", siRancher),
  portainer: brand("Containers and virtual machines", siPortainer),
  proxmox: brand("Containers and virtual machines", siProxmox),
  vmware: brand("Containers and virtual machines", siVmware),
  qemu: brand("Containers and virtual machines", siQemu),
  nutanix: brand("Containers and virtual machines", siNutanix),
  openstack: brand("Containers and virtual machines", siOpenstack),
  nomad: brand("Containers and virtual machines", siNomad),

  postgresql: brand("Databases and storage", siPostgresql),
  mysql: brand("Databases and storage", siMysql),
  mariadb: brand("Databases and storage", siMariadb),
  mongodb: brand("Databases and storage", siMongodb),
  redis: brand("Databases and storage", siRedis),
  sqlite: brand("Databases and storage", siSqlite),
  clickhouse: brand("Databases and storage", siClickhouse),
  cockroachlabs: brand("Databases and storage", siCockroachlabs),
  influxdb: brand("Databases and storage", siInfluxdb),
  apachecassandra: brand("Databases and storage", siApachecassandra),
  neo4j: brand("Databases and storage", siNeo4j),
  elasticsearch: brand("Databases and storage", siElasticsearch),
  minio: brand("Databases and storage", siMinio),
  ceph: brand("Databases and storage", siCeph),
  etcd: brand("Databases and storage", siEtcd),
  truenas: brand("Databases and storage", siTruenas),
  unraid: brand("Databases and storage", siUnraid),
  synology: brand("Databases and storage", siSynology),
  qnap: brand("Databases and storage", siQnap),
  netapp: brand("Databases and storage", siNetapp),
  openmediavault: brand("Databases and storage", siOpenmediavault),

  nginx: brand("Apps and services", siNginx),
  apache: brand("Apps and services", siApache),
  caddy: brand("Apps and services", siCaddy),
  traefikproxy: brand("Apps and services", siTraefikproxy),
  haproxy: brand("Apps and services", siHaproxy),
  rabbitmq: brand("Apps and services", siRabbitmq),
  apachekafka: brand("Apps and services", siApachekafka),
  grafana: brand("Apps and services", siGrafana),
  prometheus: brand("Apps and services", siPrometheus),
  victoriametrics: brand("Apps and services", siVictoriametrics),
  opentelemetry: brand("Apps and services", siOpentelemetry),
  uptimekuma: brand("Apps and services", siUptimekuma),
  splunk: brand("Apps and services", siSplunk),
  sentry: brand("Apps and services", siSentry),
  gitlab: brand("Apps and services", siGitlab),
  gitea: brand("Apps and services", siGitea),
  forgejo: brand("Apps and services", siForgejo),
  jenkins: brand("Apps and services", siJenkins),
  ansible: brand("Apps and services", siAnsible),
  terraform: brand("Apps and services", siTerraform),
  vault: brand("Apps and services", siVault, "HashiCorp Vault"),
  consul: brand("Apps and services", siConsul),
  keycloak: brand("Apps and services", siKeycloak),
  authentik: brand("Apps and services", siAuthentik),
  vaultwarden: brand("Apps and services", siVaultwarden),
  nextcloud: brand("Apps and services", siNextcloud),
  immich: brand("Apps and services", siImmich),
  jellyfin: brand("Apps and services", siJellyfin),
  plex: brand("Apps and services", siPlex),
  emby: brand("Apps and services", siEmby),
  homeassistant: brand("Apps and services", siHomeassistant),
  nodered: brand("Apps and services", siNodered),
  eclipsemosquitto: brand("Apps and services", siEclipsemosquitto),
  octoprint: brand("Apps and services", siOctoprint),
  frigate: brand("Apps and services", siFrigate),
  pihole: brand("Apps and services", siPihole),
  adguard: brand("Apps and services", siAdguard),
  qbittorrent: brand("Apps and services", siQbittorrent),
  wordpress: brand("Apps and services", siWordpress),
  ghost: brand("Apps and services", siGhost),
  discourse: brand("Apps and services", siDiscourse),
  mattermost: brand("Apps and services", siMattermost),
  matrix: brand("Apps and services", siMatrix),
  nodedotjs: brand("Apps and services", siNodedotjs),
  python: brand("Apps and services", siPython),
  php: brand("Apps and services", siPhp),
  go: brand("Apps and services", siGo),
  ollama: brand("Apps and services", siOllama),
  nvidia: brand("Apps and services", siNvidia),

  aws: glyph("Clouds", "AWS", "#FF9900", "amazon ec2 lightsail", "cloud"),
  azure: glyph("Clouds", "Azure", "#0089D6", "microsoft", "cloud"),
  cloud: glyph("Clouds", "Cloud", "#8B9AAE", "vps hosting"),
  googlecloud: brand("Clouds", siGooglecloud, "Google Cloud"),
  hetzner: brand("Clouds", siHetzner),
  digitalocean: brand("Clouds", siDigitalocean, "DigitalOcean"),
  vultr: brand("Clouds", siVultr),
  akamai: brand("Clouds", siAkamai, "Akamai"),
  cloudflare: brand("Clouds", siCloudflare),
  ovh: brand("Clouds", siOvh),
  scaleway: brand("Clouds", siScaleway),
  flydotio: brand("Clouds", siFlydotio),
  alibabacloud: brand("Clouds", siAlibabacloud),
} satisfies Record<string, IconEntry>;

type IconId = keyof typeof ICONS;
type Rule = [RegExp, IconId];

const isIconId = (id: string): id is IconId => Object.hasOwn(ICONS, id);
const markOf = (id: IconId): HostMark => ({ id, ...ICONS[id] });

/** For choosing from. */
export const ALL_MARKS: readonly HostMark[] = (Object.keys(ICONS) as IconId[]).map(markOf);

/** The icon with this id, or null for one this version doesn't know. */
function iconById(id: string | null | undefined): HostMark | null {
  return id && isIconId(id) ? markOf(id) : null;
}

/** Services and roles, most specific first. */
const SERVICES: Rule[] = [
  [/\b(k3s)\b/, "k3s"],
  [/\b(k8s|kube|kubernetes|rke2?|eks|gke|aks)\b/, "kubernetes"],
  [/\b(rancher)\b/, "rancher"],
  [/\b(portainer)\b/, "portainer"],
  [/\b(podman)\b/, "podman"],
  [/\b(docker|swarm)\b/, "docker"],
  [/\b(postgres|postgresql|pg|pgsql|patroni)\b/, "postgresql"],
  [/\b(mariadb)\b/, "mariadb"],
  [/\b(mysql|percona)\b/, "mysql"],
  [/\b(mongo|mongodb)\b/, "mongodb"],
  [/\b(clickhouse)\b/, "clickhouse"],
  [/\b(cockroach|crdb)\b/, "cockroachlabs"],
  [/\b(influx|influxdb)\b/, "influxdb"],
  [/\b(sqlite)\b/, "sqlite"],
  [/\b(redis|valkey)\b/, "redis"],
  [/\b(elastic|elasticsearch|opensearch)\b/, "elasticsearch"],
  [/\b(rabbit|rabbitmq)\b/, "rabbitmq"],
  [/\b(kafka)\b/, "apachekafka"],
  [/\b(minio|s3)\b/, "minio"],
  [/\b(ceph)\b/, "ceph"],
  [/\b(nginx)\b/, "nginx"],
  [/\b(grafana)\b/, "grafana"],
  [/\b(prometheus|prom)\b/, "prometheus"],
  [/\b(sentry)\b/, "sentry"],
  [/\b(jenkins)\b/, "jenkins"],
  [/\b(gitlab)\b/, "gitlab"],
  [/\b(gitea)\b/, "gitea"],
  [/\b(forgejo)\b/, "forgejo"],
  [/\b(vault)\b/, "vault"],
  [/\b(consul)\b/, "consul"],
  [/\b(nomad)\b/, "nomad"],
  [/\b(proxmox|pve)\b/, "proxmox"],
  [/\b(vmware|esxi|vsphere)\b/, "vmware"],
  [/\b(truenas)\b/, "truenas"],
  [/\b(unraid)\b/, "unraid"],
  [/\b(synology|dsm)\b/, "synology"],
  [/\b(omv|openmediavault)\b/, "openmediavault"],
  [/\b(pfsense)\b/, "pfsense"],
  [/\b(opnsense)\b/, "opnsense"],
  [/\b(openwrt)\b/, "openwrt"],
  [/\b(pihole|pi hole)\b/, "pihole"],
  [/\b(home ?assistant|hass)\b/, "homeassistant"],
  [/\b(nextcloud)\b/, "nextcloud"],
  [/\b(jellyfin)\b/, "jellyfin"],
  [/\b(plex)\b/, "plex"],
  [/\b(ollama)\b/, "ollama"],
  [/\b(tailscale|headscale)\b/, "tailscale"],
  [/\b(wireguard|wg)\b/, "wireguard"],
  [/\b(raspberry|rpi|raspi|pi[0-9]?)\b/, "raspberrypi"],
  [/\b(nvidia|cuda|gpu|dgx)\b/, "nvidia"],
  [/\b(traefik)\b/, "traefikproxy"],
  [/\b(caddy)\b/, "caddy"],
  [/\b(haproxy)\b/, "haproxy"],
  [/\b(apache|httpd)\b/, "apache"],
  [/\b(keycloak)\b/, "keycloak"],
  [/\b(vaultwarden|bitwarden)\b/, "vaultwarden"],
  [/\b(immich)\b/, "immich"],
  [/\b(adguard)\b/, "adguard"],
  [/\b(uptime kuma)\b/, "uptimekuma"],
  [/\b(octoprint)\b/, "octoprint"],
  [/\b(frigate)\b/, "frigate"],
  [/\b(openvpn)\b/, "openvpn"],
  [/\b(zerotier)\b/, "zerotier"],
  [/\b(qnap)\b/, "qnap"],
  [/\b(netapp|ontap)\b/, "netapp"],
  [/\b(openstack)\b/, "openstack"],
  [/\b(wordpress)\b/, "wordpress"],
  [/\b(l3 ?sw(itch)?|layer ?3|core ?(sw|switch)|mls)\d*\b/, "switch-l3"],
  [/\b(switch|sw)\d*\b/, "switch"],
  // "ap" is also how cloud regions in Asia begin.
  [
    /\b(access ?point|wifi|wlan|wap\d*)\b|\bap\d*\b(?! (north|south|east|west|central))/,
    "access-point",
  ],
  [/\b(firewall|fw|utm|fortigate)\d*\b/, "firewall"],
  [/\b(router|rtr|gw)\d*\b/, "router"],
  [/\b(modem|ont)\b/, "modem"],
  [/\b(printer)\b/, "printer"],
  [/\b(ups)\d*\b/, "ups"],
  [/\b(pdu)\d*\b/, "pdu"],
  [/\b(camera|cctv|nvr)\d*\b/, "camera"],
  [/\b(voip|pbx|asterisk)\b/, "phone"],
  [/\b(mail|smtp|imap|postfix)\d*\b/, "mail"],
  [/\b(dns|ns\d+)\b/, "dns"],
  [/\b(ldap|freeipa|domain controller)\b/, "directory"],
  [/\b(backup|backups|borg|restic)\b/, "backup"],
  [/\b(ci|runner|build)\b/, "build"],
  [/\b(bastion|jump|jumpbox|jumphost|jumpserver|teleport|gateway|edge)\b/, "bastion"],
  [/\b(db|database|sql)\b/, "database"],
  [/\b(cache|memcached)\b/, "cache"],
  [/\b(container|lxc|lxd|incus)\b/, "container"],
  [/\b(nas|storage|zfs)\b/, "storage"],
  [/\b(lb|load ?balancer)\d*\b/, "load-balancer"],
  [/\b(web|www|api)\b/, "web"],
  [/\b(ml|ai|llm|inference)\b/, "gpu"],
];

/** Operating systems. */
const SYSTEMS: Rule[] = [
  [/\b(ubuntu)\b/, "ubuntu"],
  [/\b(debian)\b/, "debian"],
  [/\b(fedora)\b/, "fedora"],
  [/\b(arch|archlinux)\b/, "archlinux"],
  [/\b(alpine)\b/, "alpinelinux"],
  [/\b(nixos|nix)\b/, "nixos"],
  [/\b(rocky)\b/, "rockylinux"],
  [/\b(alma|almalinux)\b/, "almalinux"],
  [/\b(centos)\b/, "centos"],
  [/\b(rhel|redhat)\b/, "redhat"],
  [/\b(suse|opensuse|sles)\b/, "opensuse"],
  [/\b(kali)\b/, "kalilinux"],
  [/\b(manjaro)\b/, "manjaro"],
  [/\b(mint)\b/, "linuxmint"],
  [/\b(popos|pop os)\b/, "popos"],
  [/\b(gentoo)\b/, "gentoo"],
  [/\b(void)\b/, "voidlinux"],
  [/\b(freebsd)\b/, "freebsd"],
  [/\b(openbsd)\b/, "openbsd"],
  [/\b(macos|mac|darwin|macmini|mbp)\b/, "apple"],
  [/\b(windows|win|wsl|win11|win10)\b/, "windows"],
  // Makers of network gear stand where the system does: a Cisco switch is a switch first.
  [/\b(cisco|catalyst|nexus|ios xe|meraki)\b/, "cisco"],
  [/\b(juniper|junos)\b/, "junipernetworks"],
  [/\b(fortinet|fortigate|fortios)\b/, "fortinet"],
  [/\b(palo ?alto|panos)\b/, "paloaltonetworks"],
  [/\b(tp ?link|omada)\b/, "tplink"],
  [/\b(netgear)\b/, "netgear"],
  [/\b(huawei)\b/, "huawei"],
  [/\b(mikrotik|routeros)\b/, "mikrotik"],
  [/\b(unifi|ubiquiti|edgerouter)\b/, "ubiquiti"],
  [/\b(talos)\b/, "talos"],
  [/\b(netbsd)\b/, "netbsd"],
  [/\b(endeavouros)\b/, "endeavouros"],
  [/\b(android|termux)\b/, "android"],
  [/\b(linux)\b/, "linux"],
];

/** Clouds and hosting providers. */
const CLOUDS: Rule[] = [
  [/\b(aws|ec2|amazon|lightsail)\b/, "aws"],
  [/\b(gcp|gce|google cloud)\b/, "googlecloud"],
  [/\b(azure)\b/, "azure"],
  [/\b(hetzner|hcloud)\b/, "hetzner"],
  [/\b(digitalocean|droplet)\b/, "digitalocean"],
  [/\b(vultr)\b/, "vultr"],
  [/\b(linode|akamai)\b/, "akamai"],
  [/\b(cloudflare)\b/, "cloudflare"],
  [/\b(ovh|ovhcloud)\b/, "ovh"],
  [/\b(scaleway)\b/, "scaleway"],
  [/\b(fly io)\b/, "flydotio"],
  [/\b(alibaba|aliyun)\b/, "alibabacloud"],
];

function normalise(text: string): string {
  return text.toLowerCase().replace(/[_.\-/:@]+/g, " ");
}

function find(rules: Rule[], sources: string[]): HostMark | null {
  // Earlier sources (tags) win over later ones (hostname).
  for (const src of sources) {
    for (const [re, id] of rules) if (re.test(src)) return markOf(id);
  }
  return null;
}

type HostLike = Pick<HostSummary, "tags" | "label" | "hostname" | "username" | "os" | "icon">;

/** Lists ask again for every host on every render. A changed host is a new object. */
const seen = new WeakMap<HostLike, HostVisual>();

export function inferHostVisual(host: HostLike): HostVisual {
  const known = seen.get(host);
  if (known) return known;
  const visual = infer(host);
  seen.set(host, visual);
  return visual;
}

function infer(host: HostLike): HostVisual {
  const sources = [host.tags.join(" "), host.label, host.hostname, host.username ?? ""].map(
    normalise,
  );
  const service = iconById(host.icon) ?? find(SERVICES, sources);
  // Tags are the user's word. After that, the server knows better than its name does.
  const said = normalise(host.os ?? "");
  const [tags = "", ...names] = sources;
  const os = find(SYSTEMS, [tags, said, ...names]);
  const cloud = find(CLOUDS, sources);
  const primary = service ?? os ?? cloud ?? markOf("server");
  const badge = primary.id === os?.id ? cloud : (os ?? cloud);
  return { primary, badge: badge?.id === primary.id ? null : badge };
}

// ---- colour helpers: keep brand marks legible on both themes ----

function rgb(hex: string): [number, number, number] {
  const n = Number.parseInt(hex.replace("#", ""), 16);
  return [(n >> 16) & 255, (n >> 8) & 255, n & 255];
}
function luminance([r, g, b]: [number, number, number]): number {
  const lin = (c: number) => {
    const s = c / 255;
    return s <= 0.03928 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
}
function contrast(a: [number, number, number], b: [number, number, number]): number {
  const [hi, lo] = [luminance(a), luminance(b)].sort((x, y) => y - x);
  return (hi + 0.05) / (lo + 0.05);
}
function toHex([r, g, b]: [number, number, number]): string {
  return `#${[r, g, b].map((c) => Math.round(c).toString(16).padStart(2, "0")).join("")}`;
}

/**
 * The brand colour, mixed toward white (dark tiles) or black (light tiles)
 * just enough to reach 3:1 against `bg` (WCAG non-text contrast).
 */
export function readableOn(brandHex: string, bgHex: string): string {
  const base = rgb(brandHex);
  const bg = rgb(bgHex);
  const target: [number, number, number] = luminance(bg) < 0.5 ? [255, 255, 255] : [0, 0, 0];
  for (let t = 0; t <= 1.0001; t += 0.05) {
    const mixed = base.map((c, i) => c + (target[i] - c) * t) as [number, number, number];
    if (contrast(mixed, bg) >= 3) return toHex(mixed);
  }
  return toHex(target);
}

/** Tile backgrounds used by `.server-icon` in app.css. */
export const TILE_BG = { dark: "#1c211e", light: "#f1f3ef" } as const;
