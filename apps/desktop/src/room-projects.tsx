import { useState } from "react";
import { FolderPlus, Plus, X } from "lucide-react";
import { Button, Checkbox, TextInput } from "./ui/components.tsx";
import { plainError } from "./capabilities.ts";
import type { API, Settings } from "./view-api.ts";

export type Project = { name: string; folders: string[]; rooms: number };

export function RoomProjects({
  api,
  room,
  library,
  selected,
  legacy,
  change,
  refresh,
}: {
  api: API;
  room: string;
  library: Project[];
  selected: string[];
  legacy: string;
  change: (names: string[]) => void;
  refresh: (settings: Settings) => void;
}) {
  const [draft, edit] = useState<Project>();
  const [original, setOriginal] = useState("");
  const [error, warn] = useState("");
  const [busy, pending] = useState(false);
  function start(project?: Project) {
    warn("");
    setOriginal(project?.name ?? "");
    edit(project ?? { name: "", folders: [legacy], rooms: 0 });
  }
  async function save(remove = false) {
    if (!draft || busy) return;
    const name = draft.name.trim();
    if (
      remove &&
      !confirm(
        "Remove “" + original + "” from your library? Files stay on disk.",
      )
    )
      return;
    if (
      !remove &&
      draft.rooms &&
      !confirm(
        "Update access in " +
          draft.rooms +
          " room(s)? This resets trust and automatic replies to Ask, clears Pigeon memory and cancels pending drafts in those rooms.",
      )
    )
      return;
    pending(true);
    warn("");
    try {
      await api(
        remove
          ? { op: "project_remove", name: original }
          : {
              op: "project_save",
              name,
              folders: draft.folders.map((f) => f.trim()),
              ...(original
                ? { previous: original, confirm_rooms: draft.rooms }
                : {}),
            },
      );
      refresh(await api<Settings>({ op: "ask_settings", room }));
      change(
        remove
          ? selected.filter((n) => n !== original)
          : original
            ? selected.map((n) => (n === original ? name : n))
            : [...selected, name],
      );
      edit(undefined);
    } catch (e) {
      warn(plainError(e));
    } finally {
      pending(false);
    }
  }
  return (
    <section className="room-projects" aria-label="Project access">
      <div className="project-heading">
        <strong>Projects</strong>
        {!draft && (
          <Button type="button" icon={<FolderPlus />} onClick={() => start()}>
            New project
          </Button>
        )}
      </div>
      {legacy && !selected.length && <small>Current folder · {legacy}</small>}
      {!draft && (
        <>
          <small>
            {library.length
              ? "Select the projects this room can use."
              : "Group related folders into a project, then reuse it in other rooms."}{" "}
            Folder paths stay local. Project and folder names may appear in
            answers.
          </small>
          {library.map((p) => (
            <div key={p.name} className="project-entry">
              <div className="project-heading">
                <Checkbox
                  label={p.name}
                  checked={selected.includes(p.name)}
                  onChange={(e) =>
                    change(
                      e.target.checked
                        ? [...selected, p.name]
                        : selected.filter((n) => n !== p.name),
                    )
                  }
                />
                <Button
                  type="button"
                  aria-label={"Edit " + p.name}
                  onClick={() => start(p)}
                >
                  Edit
                </Button>
              </div>
              <details>
                <summary>
                  {p.folders.length}{" "}
                  {p.folders.length === 1 ? "folder" : "folders"} · {p.rooms}{" "}
                  {p.rooms === 1 ? "room" : "rooms"}
                </summary>
                {p.folders.map((folder) => (
                  <code key={folder}>{folder}</code>
                ))}
              </details>
            </div>
          ))}
        </>
      )}
      {draft && (
        <fieldset disabled={busy}>
          <label>
            Project name
            <TextInput
              value={draft.name}
              maxLength={64}
              autoFocus
              onChange={(e) => edit({ ...draft, name: e.target.value })}
            />
          </label>
          {draft.folders.map((folder, i) => (
            <div key={i} className="project-heading">
              <TextInput
                aria-label={"Folder " + (i + 1)}
                placeholder="~/code/project"
                value={folder}
                onChange={(e) =>
                  edit({
                    ...draft,
                    folders: draft.folders.map((f, j) =>
                      i === j ? e.target.value : f,
                    ),
                  })
                }
              />
              {draft.folders.length > 1 && (
                <button
                  type="button"
                  aria-label={"Remove folder " + (i + 1)}
                  onClick={() =>
                    edit({
                      ...draft,
                      folders: draft.folders.filter((_, j) => j !== i),
                    })
                  }
                >
                  <X />
                </button>
              )}
            </div>
          ))}
          {draft.folders.length < 8 && (
            <Button
              type="button"
              icon={<Plus />}
              onClick={() =>
                edit({ ...draft, folders: [...draft.folders, ""] })
              }
            >
              Add folder
            </Button>
          )}
          <small>
            Use absolute paths or ~/. Up to eight folders per room.{" "}
            {draft.rooms
              ? "Edits apply to every room using this project."
              : "Save for this room below to grant access."}
          </small>
          {error && <p role="alert">{error}</p>}
          <div className="project-actions">
            <Button
              type="button"
              disabled={
                !draft.name.trim() || draft.folders.some((f) => !f.trim())
              }
              variant="primary"
              onClick={() => save()}
            >
              Save project
            </Button>
            <Button type="button" onClick={() => edit(undefined)}>
              Cancel
            </Button>
            {original && !draft.rooms && (
              <Button type="button" onClick={() => save(true)}>
                Remove project
              </Button>
            )}
          </div>
        </fieldset>
      )}
    </section>
  );
}
