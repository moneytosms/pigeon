import { createRoot } from "react-dom/client";
import { Workspace } from "./workspace.tsx";
import { transport } from "./view-api.ts";
import { takeSnapshot } from "./snapshot.ts";
import { SnapshotView } from "./snapshot-view.tsx";
import { Paired } from "./paired.tsx";
import { paired } from "./pair.ts";

const browser = import.meta.env.MODE === "browser";
const snapshot = browser ? undefined : takeSnapshot();
if (!browser && (snapshot !== undefined || paired)) void import("./style.css");
createRoot(document.getElementById("root")!).render(
  snapshot !== undefined ? (
    <SnapshotView data={snapshot} />
  ) : !browser && paired ? (
    <Paired />
  ) : (
    <Workspace api={transport()} />
  ),
);
