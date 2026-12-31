import { describe, expect, it } from "vitest";
import { ALL_MARKS, inferHostVisual } from "./hostIcon";

const host = (tags: string[], label = "box", hostname = "10.0.0.1", username = "root") => ({
  tags,
  label,
  hostname,
  username,
});

describe("inferHostVisual", () => {
  it("shows the service logo with the OS as a corner badge", () => {
    const v = inferHostVisual(host(["postgres", "ubuntu"]));
    expect(v.primary.name).toBe("PostgreSQL");
    expect(v.badge?.name).toBe("Ubuntu");
  });

  it("uses the distro logo when no service is known (like Termius)", () => {
    const v = inferHostVisual(host(["debian"]));
    expect(v.primary.name).toBe("Debian");
    expect(v.badge).toBeNull();
  });

  it("recognises Kubernetes, jump hosts and Raspberry Pis from names alone", () => {
    expect(inferHostVisual(host([], "staging-k8s-01")).primary.name).toBe("Kubernetes");
    expect(inferHostVisual(host([], "jumpserver-eu")).primary.name).toBe("Bastion");
    expect(inferHostVisual(host([], "rpi-garage")).primary.name).toBe("Raspberry Pi");
  });

  it("lets tags override the hostname", () => {
    const v = inferHostVisual(host(["redis"], "app", "db-01.internal"));
    expect(v.primary.name).toBe("Redis");
  });

  it("draws Windows and AWS with fallback glyphs in brand colour", () => {
    const v = inferHostVisual(host(["windows", "aws"]));
    expect(v.primary).toMatchObject({ id: "windows", name: "Windows" });
    expect(v.badge).toMatchObject({ name: "AWS", hex: "#FF9900" });
  });

  it("tells routers, switches and access points apart, with the maker as the badge", () => {
    const id = (...a: Parameters<typeof host>) => inferHostVisual(host(...a)).primary.id;
    expect(id([], "core-switch-1")).toBe("switch-l3");
    expect(id([], "sw03")).toBe("switch");
    expect(id([], "rtr1-ams")).toBe("router");
    expect(id([], "ap-lobby")).toBe("access-point");
    expect(id([], "fw01")).toBe("firewall");
    expect(id([], "box", "app.ap-south-1.example.com")).not.toBe("access-point");
    const v = inferHostVisual(host(["cisco", "switch"]));
    expect([v.primary.id, v.badge?.id]).toEqual(["switch", "cisco"]);
    expect(id(["cisco"])).toBe("cisco");
  });

  it("takes the chosen icon over everything, and ignores one it doesn't know", () => {
    const debian = host(["debian"], "web");
    const v = inferHostVisual({ ...debian, icon: "router" });
    expect([v.primary.id, v.badge?.id]).toEqual(["router", "debian"]);
    expect(inferHostVisual({ ...debian, icon: "from-a-newer-version" }).primary.id).toBe("web");
    expect(inferHostVisual({ ...debian, icon: "constructor" }).primary.id).toBe("web");
  });

  it("has ids that the vault accepts, and a name for each", () => {
    for (const m of ALL_MARKS) {
      expect(m.id).toMatch(/^[a-z0-9-]{1,40}$/);
      expect(m.name).toBeTruthy();
    }
    expect(new Set(ALL_MARKS.map((m) => m.name)).size).toBe(ALL_MARKS.length);
  });

  it("falls back to a generic server", () => {
    expect(inferHostVisual(host([], "box", "203.0.113.9", "me")).primary.name).toBe("Server");
  });
});

describe("readableOn", () => {
  it("lifts dark brand colours on dark tiles and keeps bright ones", async () => {
    const { readableOn, TILE_BG } = await import("./hostIcon");
    expect(readableOn("#000000", TILE_BG.dark)).not.toBe("#000000");
    expect(readableOn("#E95420", TILE_BG.dark)).toBe("#e95420");
    expect(readableOn("#FCC624", TILE_BG.light)).not.toBe("#fcc624");
  });
});
