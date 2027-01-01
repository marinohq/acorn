import { Check, CircleCheck, TriangleAlert } from "lucide-react";
import { type FormEvent, useEffect, useState } from "react";
import type { BackendClient } from "../api/client";
import type { Layout } from "../lib/layout";
import type { Look } from "../lib/look";
import { search } from "../lib/search";
import { TERMINAL_FEATURES } from "../lib/terminalFeatures";
import type {
  ContrastAudit,
  DetectedBackend,
  TerminalSettings,
  TerminalTheme,
  ThemePreset,
} from "../types";
import { AboutPanel } from "./AboutPanel";
import { InterfacePanel, TerminalPanel } from "./AppearanceSettings";
import { Form } from "./Form";
import { LooksPanel } from "./LooksPanel";
import { InTurn } from "./later";
import { Marker } from "./Marker";
import { toXtermTheme } from "./TerminalTab";
import type { Notify } from "./Toasts";
import { errorText, SearchField, ViewHeader } from "./ui";

export type AppearanceTab = "looks" | "theme" | "terminal" | "interface" | "integrations" | "about";

interface Props {
  client: BackendClient;
  settings: TerminalSettings;
  onUpdate: (updater: (prev: TerminalSettings) => TerminalSettings) => void;
  notify: Notify;
}

const NO_LOOKS: Look[] = [];

export function AppearanceView({
  client,
  settings,
  onUpdate,
  notify,
  looks = NO_LOOKS,
  onLooksChange = () => {},
  layout,
  onLayout,
  initialTab = "looks",
}: Props & {
  initialTab?: AppearanceTab;
  looks?: Look[];
  onLooksChange?: (looks: Look[]) => void;
  layout?: Layout;
  onLayout?: (change: Partial<Layout>) => void;
}) {
  const [tab, setTab] = useState<AppearanceTab>(initialTab);
  const tabs: Array<{ id: AppearanceTab; label: string }> = [
    { id: "looks", label: "Looks" },
    { id: "theme", label: "Theme" },
    { id: "terminal", label: "Terminal" },
    { id: "interface", label: "Interface" },
    { id: "integrations", label: "Integrations" },
    { id: "about", label: "About" },
  ];
  return (
    <div className="view">
      <ViewHeader
        title="Appearance"
        subtitle="Changes apply instantly and are saved on this device."
      >
        <div className="tabs-underline" role="tablist" aria-label="Appearance sections">
          {tabs.map((t) => (
            <button
              key={t.id}
              type="button"
              role="tab"
              id={`appearance-tab-${t.id}`}
              aria-selected={tab === t.id}
              aria-controls={`appearance-panel-${t.id}`}
              className={tab === t.id ? "is-active" : ""}
              onClick={(e) => {
                setTab(t.id);
                // In a narrow window the row scrolls.
                e.currentTarget.scrollIntoView?.({ block: "nearest", inline: "center" });
              }}
            >
              {tab === t.id && <Marker className="tab-underline" />}
              {t.label}
            </button>
          ))}
        </div>
      </ViewHeader>
      <div
        className="view-body"
        role="tabpanel"
        id={`appearance-panel-${tab}`}
        aria-labelledby={`appearance-tab-${tab}`}
      >
        <InTurn>
          {tab === "looks" && (
            <LooksPanel
              client={client}
              settings={settings}
              onUpdate={onUpdate}
              notify={notify}
              saved={looks}
              onSavedChange={onLooksChange}
            />
          )}
          {tab === "theme" && (
            <ThemePanel client={client} settings={settings} onUpdate={onUpdate} notify={notify} />
          )}
          {tab === "terminal" && (
            <TerminalPanel
              client={client}
              settings={settings}
              onUpdate={onUpdate}
              notify={notify}
            />
          )}
          {tab === "interface" && (
            <InterfacePanel
              client={client}
              settings={settings}
              onUpdate={onUpdate}
              notify={notify}
              layout={layout}
              onLayout={onLayout}
            />
          )}
          {tab === "integrations" && <IntegrationsPanel client={client} />}
          {tab === "about" && <AboutPanel notify={notify} client={client} />}
        </InTurn>
      </div>
    </div>
  );
}

function ThemePanel({ client, settings, onUpdate, notify }: Props) {
  const [presets, setPresets] = useState<ThemePreset[]>([]);
  const [query, setQuery] = useState("");
  const [importName, setImportName] = useState("My theme");
  const [importContent, setImportContent] = useState("");
  const [imported, setImported] = useState<TerminalTheme | null>(null);
  const [audit, setAudit] = useState<ContrastAudit | null>(null);

  useEffect(() => {
    client
      .listThemes?.()
      .then(setPresets)
      .catch((err) => notify(errorText(err), "error"));
  }, [client, notify]);

  const apply = (p: ThemePreset | null, mode: "dark" | "light") => {
    onUpdate((s) => ({
      ...s,
      theme: mode,
      themeId: p?.id ?? null,
      terminalTheme: p?.terminal ?? null,
      uiTheme: p?.ui ?? null,
    }));
  };

  const q = query.trim();
  const shown = search(presets, q, (p) => [p.name, p.ui?.is_dark === false ? "light" : "dark"]);

  async function doImport(e: FormEvent) {
    e.preventDefault();
    if (!client.importTheme) return;
    try {
      const [theme, a] = await client.importTheme(importName.trim() || "Imported", importContent);
      setImported(theme);
      setAudit(a);
      onUpdate((s) => ({ ...s, themeId: null, terminalTheme: theme, uiTheme: null }));
      notify(`Applied “${theme.name}”`, "success");
    } catch (err) {
      notify(errorText(err), "error");
    }
  }

  return (
    <>
      <div className="hosts-toolbar">
        <SearchField
          label="Filter themes"
          placeholder={`Find one of ${presets.length} themes, or “light”`}
          value={query}
          onChange={setQuery}
        />
      </div>
      <ul className="theme-grid">
        {!q && (
          <>
            <ThemeCard
              name="Default dark"
              theme={null}
              mode="dark"
              selected={!settings.themeId && !settings.terminalTheme && settings.theme === "dark"}
              onPick={() => apply(null, "dark")}
            />
            <ThemeCard
              name="Default light"
              theme={null}
              mode="light"
              selected={!settings.themeId && !settings.terminalTheme && settings.theme === "light"}
              onPick={() => apply(null, "light")}
            />
          </>
        )}
        {shown.map((p) => {
          const dark = p.ui?.is_dark ?? true;
          return (
            <ThemeCard
              key={p.id}
              name={p.name}
              theme={p.terminal}
              mode={dark ? "dark" : "light"}
              selected={settings.themeId === p.id}
              onPick={() => {
                apply(p, dark ? "dark" : "light");
                notify(`Theme: ${p.name}`);
              }}
            />
          );
        })}
      </ul>

      <section className="panel" aria-labelledby="import-theme-title">
        <h2 id="import-theme-title" className="panel-title">
          Import a terminal theme
        </h2>
        <p className="muted small">
          Kitty .conf, iTerm2 .itermcolors, base16 YAML or Windows Terminal JSON.
        </p>
        <Form className="form-stack" onSubmit={doImport}>
          <label className="field">
            <span>Theme name</span>
            <input value={importName} onChange={(e) => setImportName(e.target.value)} />
          </label>
          <label className="field">
            <span>Theme file content</span>
            <textarea
              className="mono"
              rows={4}
              value={importContent}
              spellCheck={false}
              placeholder="Paste the file here…"
              onChange={(e) => setImportContent(e.target.value)}
              required
            />
          </label>
          <div className="row">
            <button type="submit" className="btn btn-primary" disabled={!client.importTheme}>
              Import &amp; check contrast
            </button>
          </div>
        </Form>
        {audit && (
          <div className={`alert ${audit.meets_aa ? "alert-ok" : "alert-warn"}`} role="status">
            {audit.meets_aa ? (
              <CircleCheck size={15} aria-hidden="true" />
            ) : (
              <TriangleAlert size={15} aria-hidden="true" />
            )}
            <span>
              Text contrast {audit.ratio.toFixed(2)}:1 ·{" "}
              {audit.meets_aa ? "passes WCAG AA" : "below the 4.5:1 WCAG AA minimum"}
            </span>
            {!audit.meets_aa && imported && client.autoFixThemeContrast && (
              <button
                type="button"
                className="btn btn-sm"
                onClick={async () => {
                  const fixer = client.autoFixThemeContrast;
                  if (!fixer) return;
                  const [fixed, a] = await fixer(imported);
                  setImported(fixed);
                  setAudit(a);
                  onUpdate((s) => ({ ...s, terminalTheme: fixed }));
                  notify("Adjusted colours to pass WCAG AA", "success");
                }}
              >
                Fix contrast
              </button>
            )}
          </div>
        )}
      </section>
    </>
  );
}

function ThemeCard({
  name,
  theme,
  mode,
  selected,
  onPick,
}: {
  name: string;
  theme: TerminalTheme | null;
  mode: "dark" | "light";
  selected: boolean;
  onPick: () => void;
}) {
  const t = toXtermTheme(theme, mode);
  const bg = t.background ?? "#000";
  const fg = t.foreground ?? "#fff";
  const swatches = [t.red, t.green, t.yellow, t.blue, t.magenta, t.cyan];
  return (
    <li>
      <button
        type="button"
        className={`theme-card${selected ? " is-selected" : ""}`}
        aria-pressed={selected}
        onClick={onPick}
      >
        <span className="theme-preview" style={{ background: bg, color: fg }} aria-hidden="true">
          <span>
            <span style={{ color: t.green }}>❯</span> ssh{" "}
            <span style={{ color: t.blue }}>prod-api</span>
          </span>
          <span style={{ color: t.yellow }}>warn: disk 81%</span>
          <span className="theme-swatches">
            {swatches.map((c, i) => (
              <span key={i} style={{ background: c }} />
            ))}
          </span>
        </span>
        <span className="theme-name">
          {name}
          {selected && <Check size={14} aria-hidden="true" />}
        </span>
      </button>
    </li>
  );
}

function IntegrationsPanel({ client }: { client: BackendClient }) {
  const [terms, setTerms] = useState<DetectedBackend[] | null>(null);
  useEffect(() => {
    client
      .detectTerminals?.()
      .then(setTerms)
      .catch(() => setTerms([]));
  }, [client]);
  return (
    <div className="panel-grid">
      <section className="panel" aria-labelledby="ext-term-title">
        <h2 id="ext-term-title" className="panel-title">
          Your own terminal
        </h2>
        <p className="muted small">
          A host can open there instead of in the built-in terminal, with the same vault and
          host-key checks. Choose it under “Preferred terminal” when you edit a host.
        </p>
        {terms === null ? (
          <p className="muted small">Looking…</p>
        ) : (
          <YesNoList
            items={terms.map((t) => ({
              id: t.id,
              label: t.label,
              yes: t.available,
              note: t.available ? t.note : "not installed",
            }))}
          />
        )}
      </section>
      <section className="panel" aria-labelledby="proto-title">
        <h2 id="proto-title" className="panel-title">
          The built-in terminal
        </h2>
        <YesNoList
          items={TERMINAL_FEATURES.map((f) => ({
            id: f.id,
            label: f.label,
            yes: f.supported,
            note: f.supported ? undefined : "not supported",
          }))}
        />
      </section>
    </div>
  );
}

function YesNoList({
  items,
}: {
  items: Array<{ id: string; label: string; yes: boolean; note?: string }>;
}) {
  return (
    <ul className="check-list">
      {items.map((i) => (
        <li key={i.id} className={i.yes ? "is-yes" : "is-no"}>
          {i.yes ? (
            <Check size={14} aria-hidden="true" />
          ) : (
            <span className="dash" aria-hidden="true">
              –
            </span>
          )}
          <span>{i.label}</span>
          {i.note && <span className="muted small">{i.note}</span>}
        </li>
      ))}
    </ul>
  );
}
