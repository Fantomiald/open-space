import { useMemo } from 'react';
import { t } from '../i18n/index.ts';
import { liveTeamRooms, type TeamRoom } from '../room/cast.ts';
import { roomThumbnail } from '../room/thumbnail.ts';
import { useSessions } from '../state/sessions.ts';
import { AlertIcon, StartingIcon } from './Icons.tsx';

export function RoomStrip() {
  const runs = useSessions((s) => s.teams.runs);
  const sessions = useSessions((s) => s.sessions);
  const seen = useSessions((s) => s.seen);
  const shown = useSessions((s) => s.teamRoom);
  const theme = useSessions((s) => s.preferences.theme);
  const showTeamRoom = useSessions((s) => s.showTeamRoom);
  const rooms = useMemo(() => liveTeamRooms(runs, Object.values(sessions), seen), [runs, sessions, seen]);
  if (rooms.length === 0) return null;
  const words = t.room.strip;
  return (
    <nav className="cp-room-strip" aria-label={words.label}>
      <Thumbnail label={words.office} image={roomThumbnail('office', theme)} active={shown === null} onOpen={() => showTeamRoom(null)} />
      {rooms.map((room) => (
        <Thumbnail key={room.runId} label={room.name} status={room.status} image={roomThumbnail('team', theme)} active={shown === room.runId} onOpen={() => showTeamRoom(room.runId)} />
      ))}
    </nav>
  );
}

function Thumbnail({ label, image, active, status = null, onOpen }: { label: string; image: string; active: boolean; status?: TeamRoom['status']; onOpen: () => void }) {
  const words = t.room.strip;
  return (
    <button type="button" className="cp-room-strip__room" aria-pressed={active} title={words.show(label)} onClick={onOpen}>
      <img src={image} alt="" width={144} height={96} />
      <span className="cp-room-strip__label">
        <span className="cp-room-strip__name">{label}</span>
        {status === 'working' && <span className="cp-room-strip__working" role="img" aria-label={words.working}><StartingIcon /></span>}
        {status === 'waiting' && <span className="cp-room-strip__waiting" role="img" aria-label={words.waiting}><AlertIcon /></span>}
      </span>
    </button>
  );
}
