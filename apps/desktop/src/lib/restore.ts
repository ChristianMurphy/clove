import type { QueryClient } from "@tanstack/react-query";
import { toast } from "sonner";
import { api } from "./api";
import { isNameClash, restoreAsName } from "./trash";
import type { Restored } from "./types";

/**
 * Brings a clone back from the trash with a toast either way. When its name is
 * taken now, the error toast offers `<name>-restored` instead.
 */
export async function restoreFromTrash(
  qc: QueryClient,
  root: string,
  query: string,
  name: string,
  asName: string | null = null,
): Promise<Restored | null> {
  try {
    const r = await api.restoreTrash(root, query, asName);
    toast.success(`${r.clone.name} is back`, {
      description: r.note ?? (r.branch_created ? `Its branch ${r.clone.branch ?? ""} came back too` : r.clone.path),
    });
    return r;
  } catch (e) {
    const message = e instanceof Error ? e.message : String(e);
    const other = restoreAsName(asName ?? name, []);
    toast.error(`Could not restore ${name}`, {
      description: message,
      duration: 15_000,
      action: isNameClash(message)
        ? { label: `Restore as ${other}`, onClick: () => void restoreFromTrash(qc, root, query, name, other) }
        : undefined,
    });
    return null;
  } finally {
    void qc.invalidateQueries();
  }
}
