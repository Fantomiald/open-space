import { t } from '../i18n/index.ts';
import { readPreference, writePreference } from '../lib/preferences.ts';
import { ended, parsePrompt, postponed, type StarPrompt as Prompt } from '../state/star-prompt.ts';
import { StarIcon } from './Icons.tsx';
import { NoticeCard } from './NoticeCard.tsx';
import { REPOSITORY } from './SettingsDialog.tsx';

const KEY = 'star-prompt';
export const readStar = () => parsePrompt(readPreference<unknown>(KEY, null));
export const saveStar = (prompt: Prompt) => { writePreference(KEY, prompt); return prompt; };

export const markStarred = () => saveStar(ended(readStar()));

export function StarCard({ prompt, onAnswer }: { prompt: Prompt; onAnswer: (next: Prompt) => void }) {
  const words = t.common.star;
  return (
    <NoticeCard icon={<StarIcon />} title={words.title} text={words.text} close={words.close} onClose={() => onAnswer(ended(prompt))}>
      <a className="cp-button" data-variant="primary" href={REPOSITORY} target="_blank" rel="noreferrer" onClick={() => onAnswer(ended(prompt))}><StarIcon />{words.star}</a>
      <button type="button" className="cp-button" onClick={() => onAnswer(postponed(prompt, Date.now()))}>{words.later}</button>
    </NoticeCard>
  );
}
