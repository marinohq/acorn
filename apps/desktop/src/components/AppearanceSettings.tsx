// The Terminal and Interface pages of Appearance.

import { Upload } from "lucide-react";
import type { BackendClient } from "../api/client";
import { familiesOf, stackFor } from "../lib/fonts";
import { drawsWithChip } from "../lib/graphics";
import { IMAGE_TYPES, readImage } from "../lib/images";
import { type Layout, PRESETS, presetOf } from "../lib/layout";
import { DEFAULT_STYLE, UI_FONTS } from "../lib/look";
import { DEFAULT_FONT_STACK, DEFAULT_SETTINGS } from "../lib/settings";
import { shortcutLabel } from "../lib/shortcuts";
import type { AnimationLevel, CursorStyle, TerminalSettings } from "../types";
import { FontSelect, MyFonts, useFonts } from "./FontPicker";
import { Select } from "./Select";
import { ChoiceRow, SettingGroup, SettingRow, SliderRow, SwitchRow } from "./SettingRows";
import { toXtermTheme } from "./TerminalTab";
import type { Notify } from "./Toasts";
import { errorText } from "./ui";

interface Props {
  client: BackendClient;
  settings: TerminalSettings;
  onUpdate: (updater: (prev: TerminalSettings) => TerminalSettings) => void;
  notify: Notify;
}

const setter =
  (onUpdate: Props["onUpdate"]) =>
  <K extends keyof TerminalSettings>(key: K) =>
  (value: TerminalSettings[K]) =>
    onUpdate((s) => ({ ...s, [key]: value }));

const WEIGHTS = [
  { value: "300", label: "Light" },
  { value: "400", label: "Normal" },
  { value: "500", label: "Medium" },
  { value: "600", label: "Semibold" },
];
const CONTRASTS = [
  { value: "1", label: "As the theme says" },
  { value: "3", label: "At least 3:1" },
  { value: "4.5", label: "At least 4.5:1", note: "WCAG AA" },
  { value: "7", label: "At least 7:1", note: "WCAG AAA" },
];
const DEFAULT_MONO = { stack: DEFAULT_FONT_STACK, label: "Default" };
const FROM_LOOK = { stack: "", label: "From the look" };

export function TerminalPanel({ client, settings: s, onUpdate, notify }: Props) {
  const set = setter(onUpdate);
  const fonts = useFonts(client);
  return (
    <div className="settings-split">
      <div className="set-column">
        <SettingGroup title="Text">
          <SettingRow
            id="set-font"
            label="Font"
            note="Nerd Fonts add the symbols that prompts use."
          >
            <FontSelect
              label="Font"
              kind="mono"
              stack={s.fontFamily}
              fallback={DEFAULT_MONO}
              fonts={fonts}
              onChange={set("fontFamily")}
            />
          </SettingRow>
          <SettingRow
            label="Your fonts"
            note="TTF, OTF, WOFF or WOFF2. Add regular, bold and italic together."
          >
            <MyFonts
              fonts={fonts}
              notify={notify}
              onAdded={(family) => set("fontFamily")(stackFor(family, "mono"))}
              onRemoved={(family) =>
                onUpdate((prev) => ({
                  ...prev,
                  fontFamily:
                    familiesOf(prev.fontFamily)[0] === family
                      ? DEFAULT_FONT_STACK
                      : prev.fontFamily,
                  uiFontFamily:
                    familiesOf(prev.uiFontFamily ?? "")[0] === family ? "" : prev.uiFontFamily,
                }))
              }
            />
          </SettingRow>
          <SliderRow
            label="Font size"
            note={`Or ${shortcutLabel("copy").startsWith("⌘") ? "⌘" : "Ctrl"} and the mouse wheel.`}
            min={9}
            max={28}
            value={s.fontSize}
            show={(v) => `${v} px`}
            onChange={set("fontSize")}
          />
          <SettingRow label="Weight" note="Needs a font that has it.">
            <Select
              label="Weight"
              labelHidden
              value={String(s.fontWeight ?? 400)}
              options={WEIGHTS}
              onChange={(v) => set("fontWeight")(Number(v))}
            />
          </SettingRow>
          <SliderRow
            label="Line height"
            min={1}
            max={1.8}
            step={0.05}
            value={s.lineHeight ?? 1.2}
            show={(v) => v.toFixed(2)}
            onChange={set("lineHeight")}
          />
          <SliderRow
            label="Letter spacing"
            min={-1}
            max={4}
            step={0.5}
            value={s.letterSpacing ?? 0}
            show={(v) => `${v} px`}
            onChange={set("letterSpacing")}
          />
          <SettingRow label="Contrast" note="Lifts text that is hard to read on its background.">
            <Select
              label="Contrast"
              labelHidden
              value={String(s.minimumContrast ?? 1)}
              options={CONTRASTS}
              onChange={(v) => set("minimumContrast")(Number(v))}
            />
          </SettingRow>
          <details className="set-more">
            <summary>Font list as CSS</summary>
            <label className="field">
              <span>Font family</span>
              <input
                className="mono"
                value={s.fontFamily}
                spellCheck={false}
                onChange={(e) => set("fontFamily")(e.target.value)}
              />
            </label>
          </details>
        </SettingGroup>

        <SettingGroup title="Cursor">
          <ChoiceRow<CursorStyle>
            label="Cursor style"
            value={s.cursorStyle ?? "block"}
            onChange={set("cursorStyle")}
            options={[
              { value: "block", label: "Block" },
              { value: "bar", label: "Bar" },
              { value: "underline", label: "Underline" },
            ]}
          />
          <SwitchRow label="Blink" checked={s.cursorBlink ?? true} onChange={set("cursorBlink")} />
          <SwitchRow
            label="Trail"
            note="Follows the cursor when it jumps, with Motion on Smooth."
            checked={s.cursorTrail ?? true}
            onChange={set("cursorTrail")}
          />
        </SettingGroup>

        <SettingGroup title="Panels">
          <SliderRow
            label="Space around the text"
            min={0}
            max={40}
            step={2}
            value={s.padding ?? 8}
            show={(v) => `${v} px`}
            onChange={set("padding")}
          />
          <SwitchRow
            label="Fade the panels you aren't typing in"
            checked={s.dimPanels ?? false}
            onChange={set("dimPanels")}
          />
          <SwitchRow
            label="Draw with the graphics chip"
            note="Faster with a lot of output. Off uses less memory."
            checked={drawsWithChip(s)}
            onChange={set("gpuDrawing")}
          />
          <SwitchRow
            id="set-pictures"
            label="Pictures in the terminal"
            note="For programs such as chafa, yazi or img2sixel. A server can then make this computer draw pictures, so it is off at first."
            checked={s.pictures === true}
            onChange={set("pictures")}
          />
          <SettingRow label="Scrollback" note="Longer uses more memory in every session.">
            <Select
              label="Scrollback"
              labelHidden
              value={String(s.scrollback ?? 5000)}
              onChange={(v) => set("scrollback")(Number(v))}
              placeholder={`${(s.scrollback ?? 5000).toLocaleString()} lines`}
              options={[1000, 5000, 10000, 50000, 100000].map((n) => ({
                value: String(n),
                label: `${n.toLocaleString()} lines`,
              }))}
            />
          </SettingRow>
        </SettingGroup>

        <SettingGroup title="Typing">
          <SwitchRow
            label="Suggest commands"
            note="→ accepts. From your snippets and this session, never saved."
            checked={s.suggestions ?? true}
            onChange={set("suggestions")}
          />
          <SwitchRow
            label="Show typing at once on slow connections"
            note="Before the server answers. Never where a password is asked for."
            checked={s.quickEcho ?? true}
            onChange={set("quickEcho")}
          />
          <SwitchRow
            label="Tell me when a long command ends"
            note="10 seconds or more, in a session you aren't looking at. Needs a shell with marks, such as fish."
            checked={s.tellWhenDone ?? true}
            onChange={set("tellWhenDone")}
          />
          <SwitchRow
            label="Ask before destructive commands on production"
            note="rm -r, reboot, drop table and the like."
            checked={s.guardCommands ?? true}
            onChange={set("guardCommands")}
          />
          <SwitchRow
            label="Screen reader mode"
            note="Repeats the terminal's rows where a screen reader finds them."
            checked={s.screenReaderMode === true}
            onChange={set("screenReaderMode")}
          />
        </SettingGroup>
      </div>
      <Preview settings={s} />
    </div>
  );
}

function Preview({ settings: s }: { settings: TerminalSettings }) {
  const t = toXtermTheme(s.terminalTheme, s.theme);
  const prompt = (
    <>
      <span style={{ color: t.green }}>deploy@prod-api</span>:
      <span style={{ color: t.blue }}>~/app</span>${" "}
    </>
  );
  return (
    <div
      className="font-preview"
      aria-hidden="true"
      style={{
        fontFamily: s.fontFamily,
        fontSize: `${s.fontSize}px`,
        fontWeight: s.fontWeight ?? 400,
        lineHeight: s.lineHeight ?? 1.2,
        letterSpacing: `${s.letterSpacing ?? 0}px`,
        padding: `${s.padding ?? 8}px`,
        background: t.background,
        color: t.foreground,
      }}
    >
      <div>{prompt}cargo build --release</div>
      <div>
        <b style={{ color: t.green }}> Compiling</b> core-ssh v0.1.0
      </div>
      <div>
        <b style={{ color: t.green }}> Finished</b> `release` profile in 41.2s
      </div>
      <div>
        <b style={{ color: t.yellow }}>warning</b>: 0 ≠ 1 =&gt; -&gt; {"{}"} [] 0O oO lI1|
      </div>
      <div>
        <i style={{ color: t.cyan }}>italic</i> <b>bold</b> ├── src └── main.rs
      </div>
      <div>
        {prompt}
        <span
          className={`fake-cursor fc-${s.cursorStyle ?? "block"}${s.cursorBlink === false ? " is-still" : ""}`}
          style={{ background: t.cursor }}
        />
      </div>
    </div>
  );
}

const CSS_PRESETS: Array<{ name: string; css: string }> = [
  {
    name: "Compact",
    css: ".host-grid { grid-template-columns: repeat(auto-fill, minmax(220px, 1fr)); gap: 8px; }\n.host-card-main { padding: 10px 12px; }",
  },
  {
    name: "Accent glow",
    css: ".tab.is-active { box-shadow: inset 0 -2px 0 var(--accent), 0 6px 18px -8px var(--accent); }\n.btn-primary { box-shadow: 0 0 18px -4px var(--accent); }",
  },
  {
    name: "Quiet chrome",
    css: ".pane-bar { opacity: 0.6; transition: opacity 160ms; }\n.pane:hover .pane-bar { opacity: 1; }",
  },
];

export function InterfacePanel({
  client,
  settings: s,
  onUpdate,
  notify,
  layout,
  onLayout,
}: Props & { layout?: Layout; onLayout?: (change: Partial<Layout>) => void }) {
  const set = setter(onUpdate);
  const fonts = useFonts(client);
  const lookFont = UI_FONTS[(s.style ?? DEFAULT_STYLE).uiFont];
  return (
    <div className="set-column">
      {layout && onLayout && <LayoutGroup layout={layout} onLayout={onLayout} />}

      <SettingGroup title="Text">
        <SettingRow label="Interface font" note="Add your own files under Terminal, Your fonts.">
          <FontSelect
            label="Interface font"
            kind="ui"
            stack={s.uiFontFamily ?? ""}
            fallback={FROM_LOOK}
            fonts={fonts}
            onChange={set("uiFontFamily")}
          />
          {!s.uiFontFamily && (
            <span className="muted small" style={{ fontFamily: lookFont }}>
              {familiesOf(lookFont)[0]}
            </span>
          )}
        </SettingRow>
        <ChoiceRow
          label="Interface size"
          note="Also grows with the window. The terminal has its own size."
          value={String(s.uiScale ?? 1)}
          onChange={(v) => set("uiScale")(Number(v))}
          options={[
            { value: "0.9", label: "Small" },
            { value: "1", label: "Normal" },
            { value: "1.15", label: "Large" },
            { value: "1.3", label: "Larger" },
          ]}
        />
      </SettingGroup>

      <SettingGroup title="Motion">
        <ChoiceRow<AnimationLevel>
          label="Motion"
          note="Your system's reduce-motion setting always counts."
          value={s.animationLevel ?? "full"}
          onChange={set("animationLevel")}
          options={[
            { value: "full", label: "Smooth" },
            { value: "reduced", label: "Reduced" },
            { value: "off", label: "Off" },
          ]}
        />
        {(s.animationLevel ?? "full") === "full" && (
          <ChoiceRow
            label="Speed"
            value={String(s.motionSpeed ?? 1)}
            onChange={(v) => set("motionSpeed")(Number(v))}
            options={[
              { value: "0.6", label: "Quick" },
              { value: "1", label: "Normal" },
              { value: "1.6", label: "Relaxed" },
            ]}
          />
        )}
      </SettingGroup>

      <SettingGroup title="Connections">
        <SwitchRow
          label="Reconnect by itself"
          note="When a connection drops, not when you log out."
          checked={s.autoReconnect !== false}
          onChange={set("autoReconnect")}
        />
      </SettingGroup>

      <SettingGroup title="App image" note="For the main window and the lock screen.">
        <div className="row">
          <label className="btn file-btn">
            <Upload size={14} aria-hidden="true" /> Choose app image
            <input
              type="file"
              accept={IMAGE_TYPES}
              className="sr-only"
              onChange={async (e) => {
                const f = e.target.files?.[0];
                e.target.value = "";
                if (!f) return;
                try {
                  set("mascotUrl")(await readImage(f, 256));
                  notify("App image updated", "success");
                } catch (err) {
                  notify(errorText(err), "error");
                }
              }}
            />
          </label>
          {s.mascotUrl && (
            <button
              type="button"
              className="btn btn-ghost"
              onClick={() => set("mascotUrl")(undefined)}
            >
              Use the default image
            </button>
          )}
        </div>
      </SettingGroup>

      <SettingGroup
        title="Custom CSS"
        note={
          <>
            Override tokens such as <code>--accent</code>, <code>--bg-canvas</code> or{" "}
            <code>--radius</code>.
          </>
        }
      >
        <div className="row">
          {CSS_PRESETS.map((p) => (
            <button
              key={p.name}
              type="button"
              className="btn btn-sm"
              onClick={() => set("customCss")(p.css)}
            >
              {p.name}
            </button>
          ))}
        </div>
        <textarea
          className="mono"
          aria-label="Custom CSS editor"
          rows={6}
          spellCheck={false}
          value={s.customCss ?? ""}
          placeholder=":root { --accent: #ff9e64; }"
          onChange={(e) => set("customCss")(e.target.value)}
        />
      </SettingGroup>

      <div>
        <button
          type="button"
          className="btn btn-ghost-danger"
          onClick={() => {
            onUpdate(() => ({ ...DEFAULT_SETTINGS }));
            notify("Appearance reset to defaults");
          }}
        >
          Reset all appearance settings
        </button>
      </div>
    </div>
  );
}

function LayoutGroup({
  layout,
  onLayout,
}: {
  layout: Layout;
  onLayout: (change: Partial<Layout>) => void;
}) {
  const preset = presetOf(layout);
  return (
    <SettingGroup title="Layout">
      <div className="preset-cards" role="radiogroup" aria-label="Layout">
        {PRESETS.map((p) => (
          // biome-ignore lint/a11y/useSemanticElements: a card with a picture, not a plain radio
          <button
            key={p.id}
            type="button"
            role="radio"
            aria-checked={preset === p.id}
            className="preset-card"
            onClick={() => onLayout(p.is)}
          >
            <span className={`preset-pic preset-${p.id}`} aria-hidden="true">
              <i />
              <i />
              <i />
            </span>
            <strong>{p.name}</strong>
            <span className="muted small">{p.note}</span>
          </button>
        ))}
      </div>
      <ChoiceRow
        label="Sidebar"
        note={`${shortcutLabel("list")} shows and hides it. While it is hidden, move the mouse to the window's edge to look at it.`}
        value={layout.list ? "shown" : "hidden"}
        onChange={(v) => onLayout({ list: v === "shown" })}
        options={[
          { value: "shown", label: "Shown" },
          { value: "hidden", label: "Hidden" },
        ]}
      />
      <SwitchRow
        label="Keep the page icons when the sidebar is hidden"
        checked={layout.icons}
        onChange={(icons) => onLayout({ icons })}
      />
      <ChoiceRow
        label="Open sessions"
        note={
          layout.sessions === "server" && !layout.list
            ? "Shown as tabs while the sidebar is hidden."
            : undefined
        }
        value={layout.sessions}
        onChange={(sessions) => onLayout({ sessions })}
        options={[
          { value: "server", label: "Under their server" },
          { value: "tabs", label: "Tabs on top" },
        ]}
      />
      <ChoiceRow
        label="Files"
        value={layout.files}
        onChange={(files) => onLayout({ files })}
        options={[
          { value: "beside", label: "Beside the terminal" },
          { value: "page", label: "On their own page" },
        ]}
      />
      <ChoiceRow
        label="Start page"
        value={layout.start}
        onChange={(start) => onLayout({ start })}
        options={[
          { value: "server", label: "Last server" },
          { value: "prompt", label: "Prompt" },
          { value: "home", label: "Where you left off" },
          { value: "map", label: "Map" },
        ]}
      />
      <ChoiceRow
        label="Sessions in the sidebar"
        note={
          layout.order !== "needs"
            ? undefined
            : layout.sessions === "tabs" || !layout.list
              ? "Sessions are sorted once they are shown in the sidebar."
              : "First what needs you (a command failed, the connection was lost, or the terminal bell), then running, finished and quiet. Commands are followed in shells that mark them, as fish 4 does. Others need one setting on the server."
        }
        value={layout.order}
        onChange={(order) => onLayout({ order })}
        options={[
          { value: "place", label: "Under their server" },
          { value: "needs", label: "What needs you first" },
        ]}
      />
      <SwitchRow
        label="Draw the way to the server above its terminal"
        checked={layout.way}
        onChange={(way) => onLayout({ way })}
      />
    </SettingGroup>
  );
}
