import { Copy } from "lucide-react";
import { useState } from "react";
import { version } from "../../package.json";
import { APP_NAME } from "../brand";
import { search } from "../lib/search";
import { Mascot, Wordmark } from "./Logo";
import { SettingGroup, SettingRow } from "./SettingRows";
import type { Notify } from "./Toasts";
import { errorText, SearchField } from "./ui";

interface Notice {
  names: string;
  text: string;
}

const LINE = `\n${"=".repeat(78)}\n`;

/** Takes the file apart that `scripts/build-notices.mjs` writes. */
export function readNotices(file: string): { packages: string[]; notices: Notice[] } {
  const [head = "", ...rest] = `\n${file}`.split(LINE);
  const notices: Notice[] = [];
  for (let i = 0; i + 1 < rest.length; i += 2)
    notices.push({ names: rest[i] ?? "", text: (rest[i + 1] ?? "").trim() });
  const packages = head.split("\n").filter((l) => /^\S+ \d\S* {2}\S/.test(l));
  return { packages, notices };
}

/** What a bug report needs, and nothing that says who or where you are. */
export const aboutThisApp = () =>
  `${APP_NAME} ${version}\nSystem: ${navigator.platform}\nWeb view: ${navigator.userAgent}`;

export function AboutPanel({ notify }: { notify: Notify }) {
  const [found, setFound] = useState<ReturnType<typeof readNotices> | null>(null);
  const [query, setQuery] = useState("");

  async function open() {
    try {
      const file = await fetch("/third-party.txt");
      const text = await file.text();
      // The development server answers with the page itself when the file wasn't made.
      if (!file.ok || text.startsWith("<")) throw new Error("This build comes without the list");
      setFound(readNotices(text));
    } catch (err) {
      notify(errorText(err), "error");
    }
  }

  const shown = found ? search(found.notices, query, (n) => [n.names]) : [];
  return (
    <div className="set-column">
      <div className="about-brand">
        <Wordmark label={APP_NAME} />
        <Mascot />
      </div>
      <SettingGroup title={`${APP_NAME} ${version}`}>
        <SettingRow
          label="For a bug report"
          note="The version, and which system and web view it runs on."
        >
          <button
            type="button"
            className="btn"
            onClick={async () => {
              await navigator.clipboard?.writeText(aboutThisApp());
              notify("Copied", "success");
            }}
          >
            <Copy size={14} aria-hidden="true" /> Copy details
          </button>
        </SettingRow>
        <SettingRow
          label="Private by design"
          note="No account, no usage data, no check for updates. It talks to your servers, and to addresses you enter."
        >
          {null}
        </SettingRow>
        <SettingRow label="Licence" note="Free to use, change and share.">
          MIT or Apache-2.0
        </SettingRow>
      </SettingGroup>
      <SettingGroup
        title="Software by others"
        note="This app is built on the work of many people. These are their licences."
        action={
          !found && (
            <button type="button" className="btn" onClick={() => void open()}>
              Show licences
            </button>
          )
        }
      >
        {found && (
          <>
            <SearchField
              label="Find a package"
              placeholder={`Find one of ${found.packages.length} packages`}
              value={query}
              onChange={setQuery}
            />
            <ul className="notices">
              {shown.map((n) => (
                <li key={n.names}>
                  <details>
                    <summary>{n.names}</summary>
                    <pre>{n.text}</pre>
                  </details>
                </li>
              ))}
            </ul>
          </>
        )}
      </SettingGroup>
    </div>
  );
}
