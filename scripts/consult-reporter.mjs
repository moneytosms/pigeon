// Optional Node 24 test reporter. Only the final aggregate matters; no
// inspection or serialization of individual events, names, paths or errors.
import { recordSummary } from "./consult-record.mjs";

export default async function* report(source) {
  let summary;
  for await (const { type, data } of source) {
    if (type !== "test:summary" || data.file !== undefined || data.entryFile !== undefined) continue;
    if (summary !== undefined) { yield "Pigeon: multiple runs not supported. No record written.\n"; return; }
    summary = { success: data.success, counts: data.counts };
  }
  try {
    recordSummary(summary);
    yield "Pigeon: recorded totals in .pigeon-checks-v1 for private review.\n";
  } catch {
    yield "Pigeon: no usable record created. Check directory permissions and prior records.\n";
  }
}
