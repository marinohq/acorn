import type { CSSProperties } from "react";
import type { CustomEnvironment, Environment, HostSummary } from "../types";

export const BUILT_IN_ENVIRONMENTS = ["none", "dev", "staging", "prod"] as const;
export const MAX_ENVIRONMENT_NAME = 24;

export function isCustom(env: Environment): env is CustomEnvironment {
  return typeof env === "object";
}

/** The name to show; empty for "none". */
export function envName(env: Environment): string {
  if (isCustom(env)) return env.name;
  return env === "none" ? "" : env;
}

/** Production guards apply: paste confirmation, warnings, the watermark. */
export function isProtected(env: Environment | undefined): boolean {
  if (env === undefined) return false;
  return isCustom(env) ? env.protected : env === "prod";
}

/** The colour of a custom environment. Built-in ones are coloured in app.css. */
export function envColor(env: Environment | undefined): string | undefined {
  return env !== undefined && isCustom(env) && /^#[0-9a-f]{6}$/i.test(env.color)
    ? env.color
    : undefined;
}

/** Puts the environment's colour on an element for the style sheet, which makes it readable
 * on the theme and offers it as `--env`. Nothing for "none". */
export function envAttributes(env: Environment | undefined): {
  "data-env"?: string;
  style?: CSSProperties;
} {
  if (env === undefined || env === "none") return {};
  if (!isCustom(env)) return { "data-env": env };
  const color = envColor(env);
  return color ? { "data-env": "custom", style: { "--env-own": color } as CSSProperties } : {};
}

/** Every custom environment in use, by name. */
export function customEnvironments(hosts: readonly HostSummary[]): CustomEnvironment[] {
  const byName = new Map<string, CustomEnvironment>();
  for (const { environment } of hosts)
    if (isCustom(environment)) byName.set(environment.name, environment);
  return [...byName.values()].sort((a, b) => a.name.localeCompare(b.name));
}

/** Why a new name can't be used, or null. The core checks the same rules on save. */
export function environmentNameProblem(name: string): string | null {
  const n = name.trim();
  if (!n) return "Give the environment a name.";
  if (n.length > MAX_ENVIRONMENT_NAME) return `Use at most ${MAX_ENVIRONMENT_NAME} characters.`;
  if ((BUILT_IN_ENVIRONMENTS as readonly string[]).includes(n.toLowerCase()))
    return `“${n}” is built in. Pick another name.`;
  return null;
}
