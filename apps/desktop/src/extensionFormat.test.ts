import Ajv2020 from "ajv/dist/2020";
import { expect, it } from "vitest";
import cases from "../../../community/extension-format/cases.json";
import schema from "../../../community/extension-format/schema.json";
import { BUNDLED_EXTENSIONS, isExtension } from "./lib/extensions";

// "strictRequired" wants every required name repeated next to it, also inside anyOf.
const ajv = new Ajv2020({ strict: true, strictRequired: false });
const check = ajv.compile(schema);

it("the published schema accepts every extension that comes with Acorn", () => {
  for (const e of BUNDLED_EXTENSIONS)
    expect(check(e), `${e.id}: ${ajv.errorsText(check.errors)}`).toBe(true);
});

it("the schema and the shared cases agree", () => {
  for (const c of cases.valid) {
    expect(check(c.extension), `${c.name}: ${ajv.errorsText(check.errors)}`).toBe(true);
    expect(isExtension(c.extension), c.name).toBe(true);
  }
  for (const c of cases.invalid) expect(check(c.extension), c.name).toBe(!c.schema);
});
