import { useQueryClient } from "@tanstack/react-query";
import { useNavigate } from "@tanstack/react-router";
import { useOpenSessions } from "@/components/sessions";
import { type CloneAction, type CloneEffects, cloneActions } from "@/lib/clone-actions";
import { resolveInTerminal, startOp } from "@/lib/ops";
import { usePrefs } from "@/lib/prefs";
import {
  checkpointNow,
  copyText,
  forkClone,
  openIn,
  useClones,
  useMountToggle,
  useRepoConfig,
  useRepoList,
  useSessions,
} from "@/lib/queries";
import type { CloneInfo } from "@/lib/types";
import { setBulbs, setUi } from "@/lib/ui";

/** Opens a clone's changes in the diff view. */
export function useOpenDiff(root: string) {
  const navigate = useNavigate();
  const repoId = useRepoList().data?.find((r) => r.root === root)?.id;
  return (c: CloneInfo) => {
    if (repoId && c.mounted) void navigate({ to: "/repo/$repoId/diff/$clone", params: { repoId, clone: c.name } });
  };
}

/**
 * A clone's actions, wired to the app; none for no clone. `sessions: false` skips the sessions
 * query (the popover never shows that action and shouldn't poll the index).
 */
export function useCloneActions(root: string, c: CloneInfo | undefined, { sessions = true } = {}): CloneAction[] {
  const prefs = usePrefs();
  const mount = useMountToggle(root);
  const openDiff = useOpenDiff(root);
  const openSessions = useOpenSessions(root);
  const qc = useQueryClient();
  const clones = useClones(root).data ?? [];
  const linked = useSessions(sessions ? root : undefined).data;
  const links = linked && c ? (linked[c.name] ?? []) : undefined;
  const resolver = useRepoConfig(c?.operation ? root : undefined).data?.config.update?.resolver;
  const fx: CloneEffects = {
    openIn: (path, app) => void openIn(path, app),
    copyText: (text, toast) => void copyText(text, toast),
    openDiff,
    openSessions,
    startOp: (req) => void startOp(req),
    resolve: resolveInTerminal,
    checkpoint: (r, name) => void checkpointNow(qc, r, name),
    fork: forkClone,
    mount: (v) => mount.mutate(v),
    setUi,
    setBulbs,
  };
  if (!c) return [];
  return cloneActions(c, { root, clones, editor: prefs.editor, terminal: prefs.terminal, links, resolver }, fx);
}
