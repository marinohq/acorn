# Extension format, version 1

One JSON file that lists things on a server and offers commands for them. The format doesn't depend on Acorn: any SSH client or web tool can read it. To write an extension for Acorn, start with [Extensions](building-plugins.md).

- Schema: [`schema.json`](../community/extension-format/schema.json). Add `"$schema"` in your editor's settings, not in the file: unknown fields are refused.
- Test cases for programs that read the format: [`cases.json`](../community/extension-format/cases.json).

## The file

UTF-8, at most 64 KB. Unknown fields are an error, so a typo is never ignored.

| Field | Needed | Meaning |
|---|---|---|
| `format` | yes | Always `acorn-extension/1` |
| `id` | yes | Lowercase letters, digits and dashes, up to 64 |
| `name`, `author` | yes | Up to 40 characters |
| `description` | yes | Up to 200 characters |
| `views` | one of the two | Up to 12 lists |
| `actions` | one of the two | Up to 12 commands that don't belong to an item |

### A view

| Field | Needed | Meaning |
|---|---|---|
| `title` | yes | Up to 40 characters |
| `command` | yes | Prints one item per line, columns separated by tabs. No placeholders |
| `columns` | no | Up to 8 names. Without them the output is shown as text |
| `json` | no | For a command that prints JSON: one path per column, such as `metadata.name` or `ports.0`. See below |
| `actions` | no | Up to 12 commands for the selected item |
| `refresh` | no | Run the command again every 5 to 3600 seconds while the list is on screen |
| `status` | no | `column`, and lists of words in `good`, `warn` and `bad`. An item gets the colour of the list that has the start of its cell, in any case. If several match, `bad` wins, then `warn` |
| `meter` | no | A column of percentages, such as `73%`, to draw as a bar |

With `json`, the output can be a list, an object with a list called `items`, or one object after another. A missing value is an empty cell, and a list of values is joined with commas.

Without it, lines with fewer cells are padded. Extra cells stay with the last column. Empty lines are dropped.

### An action

| Field | Needed | Meaning |
|---|---|---|
| `title` | yes | Up to 40 characters |
| `command` | yes | May contain placeholders |
| `run` | no | `background` (the default), or `terminal`: put it on the prompt without pressing Enter |
| `confirm` | no | `true` asks first and shows the finished command |
| `inputs` | no | Up to 4 questions, each with `name`, `label` and an optional `default` |

Column and input names start with a lowercase letter, then lowercase letters, digits and `_`, up to 32 characters. An input can't have the name of a column.

## Placeholders

`{{name}}` stands for a column of the selected item, or an input. Anything else in braces, such as Docker's `{{.Names}}`, is left alone.

A value comes from the server or from typing. Either way it is **untrusted**, and always becomes exactly one word for the shell:

1. Put it in single quotes, and write each single quote inside it as `'\''`.
2. Refuse a value that is empty, longer than 1024 bytes, contains a backslash, control character, or a character that is invisible or changes the direction of text.
3. Refuse a value that starts with `-` where the placeholder begins a word. It would be read as an option.

Refuse the whole file if a placeholder

- is inside single quotes, double quotes or backquotes,
- is in a command that has `$(…)`, backquotes or `${…:…}` inside double quotes, because quotes begin anew in there,
- follows a backslash or `$`,
- is the command itself, at the start or after `|`, `;`, `&` or `(`,
- or has no column or input with its name.

Also refuse a command that has an unclosed quote, a control character or a line break, is empty, or is longer than 4096 bytes.

Quoting can't protect a value that is read as code again, as in `eval` or `sh -c`.

## What a program has to do

- Show every command before someone adds the extension, and again after a change.
- Show the finished command before running one with `confirm`.
- Never press Enter for a `terminal` command.
- Never run an action by itself. Only a view's own command may run without a click.
- Limit the time and the output of background commands. Acorn stops at 30 seconds and 1 MB.
- Treat the output as text, never as HTML or terminal codes.
