import { useGit } from '../state/git.ts';
import { useSessions } from '../state/sessions.ts';

export function useSessionDiff(sessionId: string) {
  const changes = useSessions((s) => s.changes[sessionId]);
  const repos = useGit((s) => s.states[sessionId]?.repos);
  const files = repos ? repos.flatMap((repo) => repo.files.filter((file) => file.mine)) : changes?.files ?? [];
  return { files: files.length, added: files.reduce((sum, file) => sum + file.added, 0), removed: files.reduce((sum, file) => sum + file.removed, 0) };
}
