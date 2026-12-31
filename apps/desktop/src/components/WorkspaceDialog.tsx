import { useState } from "react";
import { Form } from "./Form";
import { Modal } from "./ui";

interface Props {
  count: number;
  onSave: (name: string) => void;
  onClose: () => void;
}

export function WorkspaceDialog({ count, onSave, onClose }: Props) {
  const [name, setName] = useState("");
  return (
    <Modal
      title="Save workspace"
      description={`Reopen ${count === 1 ? "this session" : `these ${count} sessions`} together from the Hosts page or the command palette.`}
      size="sm"
      onClose={onClose}
      footer={
        <>
          <button type="button" className="btn" onClick={onClose}>
            Cancel
          </button>
          <button
            type="submit"
            form="workspace-form"
            className="btn btn-primary"
            disabled={!name.trim()}
          >
            Save workspace
          </button>
        </>
      }
    >
      <Form
        id="workspace-form"
        onSubmit={(e) => {
          e.preventDefault();
          if (name.trim()) onSave(name.trim());
        }}
      >
        <label className="field">
          <span>Name</span>
          <input
            value={name}
            maxLength={60}
            placeholder="Homelab morning check"
            // biome-ignore lint/a11y/noAutofocus: the dialog has a single field
            autoFocus
            onChange={(e) => setName(e.target.value)}
          />
        </label>
      </Form>
    </Modal>
  );
}
