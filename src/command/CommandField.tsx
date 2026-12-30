import { forwardRef, useEffect, useImperativeHandle, useLayoutEffect, useMemo, useRef, useState, type ClipboardEvent, type CSSProperties } from 'react';
import { findPathMentions, folderOfPath, pathMention, type PathEntry } from '../../shared/file-mentions.ts';
import { findMentions, mentionAt, mentionNames } from '../../shared/mentions.ts';
import { providerCan, type SessionInfo, type SlashCommand, type WorkerCli } from '../../shared/protocol.ts';
import { fold, foldQuery } from '../../shared/search.ts';
import { toolsNotSessions } from '../../shared/tools.ts';
import { t } from '../i18n/index.ts';
import { folderName } from '../lib/format.ts';
import { homeOf, machineOf, onComputer } from '../state/machines.ts';
import { toolTint } from '../lib/tool-mark.ts';
import { usePhone } from '../lib/phone.ts';
import { commandAt, commandSuggestions, sessionCommands, typedName, withOwnCommands } from '../state/commands.ts';
import { machineOfScope, type PathScope } from '../state/path-mentions.ts';
import { recall } from '../state/recall.ts';
import { commandsIn, useSessions } from '../state/sessions.ts';
import { agentName } from '../state/agent-name.ts';
import { AgentMark } from './AgentMark.tsx';
import { FileIcon, FolderIcon } from './Icons.tsx';
import { SessionPin } from './SessionFace.tsx';
import { ToolMark } from './ToolLogo.tsx';
import { usePanelAbove } from './usePanelAbove.ts';
import { usePathMentions } from './usePathMentions.ts';
import { useShortcutText } from './useShortcut.ts';
import type { MentionableTool } from './useNamedTools.ts';

const MAX_SUGGESTIONS = 8;
const AT_FIRST = { sessions: 3, tools: 3 };

/** A session the field can name with "@", and a word on it (its folder, at rest). */
export interface Mentionable { name: string; detail: string; session: SessionInfo; run?: string; agent?: { name: string; job: string } }

/** The sessions to name with "@" (the server introduces them to Claude, see Sessions.introduceMentioned), but `exceptId`. */
export function useMentionable(exceptId?: string, machine = machineOf(exceptId ?? '') ?? undefined): Mentionable[] {
  const sessions = useSessions((s) => s.sessions);
  const runs = useSessions((s) => s.teams.runs);
  return useMemo(() => {
    const own = exceptId ? sessions[exceptId]?.team?.runId : undefined;
    // a session names those of its own computer: a machine knows none of this one's, and pipelines are this one's
    const pipelines = machine ? [] : runs.flatMap((run) => {
      const lead = run.leadSessionId ? sessions[run.leadSessionId] : undefined;
      if (run.ended || !lead || run.id === own) return [];
      return [{ name: run.teamName, run: run.id, session: { ...lead, name: run.teamName, title: run.teamName, tags: run.tags ?? [] }, detail: t.composer.composer.pipeline(lead.name) }];
    });
    const others = onComputer(Object.values(sessions), machine).filter((other) => other.id !== exceptId)
      .map((other) => ({ name: other.name, session: other, detail: [folderName(other.cwd), other.resting ? t.composer.composer.resting : ''].filter(Boolean).join(' · ') }));
    return [...pipelines, ...others];
  }, [sessions, runs, exceptId, machine]);
}

/**
 * A line of the suggestions: a command, a session (`aside`: its tags, after its name), a tool (`logo`) or a path (`icon`). `insert`
 * replaces what is typed, the caret going `caret` characters into it (by default after it); typed as `whole`, Enter sends.
 */
interface Suggestion { key: string; label: string; aside?: string; hint?: string; description?: string; insert: string; caret?: number; whole: string; face?: SessionInfo; agent?: Mentionable['agent']; icon?: 'file' | 'folder'; logo?: string }

/**
 * The sessions whose name or one of its tags starts with what follows the "@", then those whose name or tag holds it,
 * accents and case aside: one line each, its name then its tags. Completing writes the one typed: a tag when only it fits.
 */
const MIRRORED = ['font-family', 'font-size', 'font-weight', 'font-style', 'letter-spacing', 'word-spacing', 'line-height', 'text-indent', 'tab-size', 'padding-top', 'padding-right', 'padding-bottom', 'padding-left', 'border-top-width', 'border-right-width', 'border-bottom-width', 'border-left-width', 'box-sizing'];

/** Whose a command of the agent is, after its name: a `$` name is one of the agent's skills ("$review", Codex's way of calling them). */
const agentCommandMark = (name: string, agent: string): string => (name.startsWith('$') ? t.composer.composer.agentSkill(agent) : t.composer.composer.agentCommand(agent));

function mentionSuggestions(people: readonly Mentionable[], tools: readonly MentionableTool[], typed: string): Suggestion[] {
  const word = fold(typed).folded;
  const line = (person: Mentionable, test: (folded: string) => boolean): Suggestion | null => {
    const { name, session: { title, tags = [] } } = person;
    const written = (title && test(foldQuery(title)) ? title : null) ?? (test(foldQuery(name)) ? name : null) ?? tags.find((tag) => test(foldQuery(tag))) ?? null;
    if (!written) return null;
    return { key: person.run ? `run:${person.run}` : `session:${person.session.id}`, label: `@${title || name}`, aside: tags.join(', ') || undefined, description: person.detail, insert: `@${written} `, whole: `@${written}`, face: person.session, agent: person.agent };
  };
  const starting = people.map((person) => line(person, (folded) => folded.startsWith(word)));
  const holding = people.map((person, index) => (starting[index] ? null : line(person, (folded) => folded.includes(word))));
  const toolLines = tools.map((tool): Suggestion & { at: number } => ({
    key: `tool:${tool.name}`, label: `@${tool.name}`, description: tool.detail, insert: `@${tool.name} `, whole: `@${tool.name}`, logo: tool.shownLogo, at: foldQuery(tool.name).indexOf(word),
  }));
  const kept = (lines: readonly (Suggestion | null)[]) => lines.filter((suggestion): suggestion is Suggestion => !!suggestion);
  const [toolsStarting, toolsHolding] = [toolLines.filter((line) => line.at === 0), toolLines.filter((line) => line.at > 0)];
  if (word) return [...kept(starting), ...toolsStarting, ...kept(holding), ...toolsHolding];
  const sessions = kept(starting);
  return [...sessions.slice(0, AT_FIRST.sessions), ...toolsStarting.slice(0, AT_FIRST.tools), ...sessions.slice(AT_FIRST.sessions), ...toolsStarting.slice(AT_FIRST.tools)];
}

/** The files and folders found, one line each: its name, and the folder it is in (`root`, the folder's own name, at its top). */
function pathSuggestions(paths: readonly PathEntry[], root: string): Suggestion[] {
  return paths.map((entry) => {
    const name = entry.path.slice(entry.path.lastIndexOf('/') + 1);
    return { key: `path:${entry.path}`, label: entry.folder ? `${name}/` : name, description: folderOfPath(entry.path) || root, icon: entry.folder ? 'folder' : 'file', ...pathMention(entry) };
  });
}

interface Mark { start: number; end: number; is: 'session' | 'tool' | 'file'; logo?: string }

interface Props {
  id: string;
  label: string;
  value: string;
  onChange: (value: string) => void;
  /** Enter (without Shift) once no suggestion is waiting to be completed */
  onSubmit: () => void;
  onCut?: () => void;
  sent?: () => readonly string[];
  placeholder: string;
  rows?: number;
  /** pasting into the field (a screenshot is attached, see useAttachments) */
  onPaste?: (event: ClipboardEvent) => void;
  /** "!" typed first turns the field into a shell command, as in Claude Code (see below) */
  shell?: boolean;
  /** the session's folder: its own commands are offered too */
  cwd?: string;
  /** the commands of the agent a session runs on, offered instead of Claude Code's */
  agentCommands?: readonly SlashCommand[];
  /** a session's field: Snowkite's own commands are offered too (/tag, /focus…) */
  own?: boolean;
  /** what runs the session (absent: Claude): the commands only Claude Code has are not offered to another */
  provider?: WorkerCli | 'claude';
  /** the sessions "@" names: suggested as it is typed, and marked in the text */
  people?: readonly Mentionable[];
  /** the tools "@" names, each shown with its logo */
  tools?: readonly MentionableTool[];
  /** the folder whose files and folders "@" offers too, after the sessions (Claude Code reads what they name) */
  paths?: PathScope;
  /** the next message Claude Code predicts: shown in grey while the field is empty, written by Tab */
  suggestion?: string;
}

const NO_COMMANDS: readonly SlashCommand[] = [];
const NO_TOOLS: readonly MentionableTool[] = [];

/**
 * A message field that suggests the slash commands as soon as a word starts with "/", at the start or in the middle
 * of the message (Tab or Enter completes it where it is), and after an "@" the sessions, marked once named, then the
 * files and folders of `paths` (a folder completed goes on with what is in it, see shared/file-mentions.ts). With
 * `shell`, like Claude Code's bash mode: a "!" typed first becomes a prompt in front of the field instead of text (the
 * value keeps it: "!ls"), and Backspace at the very start takes it away, back to a message. Like Claude Code's prompt
 * suggestions, an empty field shows `suggestion` in grey, and Tab writes it, ready to send or to change.
 */
export const CommandField = forwardRef<HTMLTextAreaElement, Props>(function CommandField({ id, label, value, onChange, onSubmit, onCut, sent, placeholder, rows = 3, onPaste, shell = false, cwd, agentCommands, own = false, provider, people, tools: offeredTools = NO_TOOLS, paths, suggestion }, ref) {
  const shellMode = shell && value.startsWith('!');
  // the space after the "!" is the prompt's, not the command's
  const shown = shellMode ? value.slice(1).replace(/^ +/, '') : value;
  const offered = value === '' ? suggestion : undefined;
  const [active, setActive] = useState(0);
  /** the user closed the suggestions with Escape; they come back on the next keystroke */
  const [dismissed, setDismissed] = useState(false);
  /** a draft that holds a command offers nothing until the user is back in the field */
  const [focused, setFocused] = useState(false);
  const list = useRef<HTMLUListElement>(null);
  const field = useRef<HTMLDivElement>(null);
  const area = useRef<HTMLTextAreaElement>(null);
  useImperativeHandle(ref, () => area.current!, []);
  /** where the caret is in the value, as the user moves it */
  const [caret, setCaret] = useState(value.length);
  // a session or a folder of a machine has that machine's commands
  const home = machineOfScope(paths);
  const claudeCommands = useSessions((s) => commandsIn(s, cwd, home));
  const agents = useSessions((s) => homeOf(s, { machine: home ?? undefined }).preferences?.agents);
  const agentLabel = provider && provider !== 'claude' ? agentName(provider, { agents }) : null;
  const searchKeys = useShortcutText('search');
  const commands = useMemo(() => {
    const base = own ? withOwnCommands(claudeCommands, true, searchKeys, provider) : providerCan(provider, 'slashCommands') ? claudeCommands : NO_COMMANDS;
    return sessionCommands(base, agentCommands);
  }, [claudeCommands, agentCommands, own, searchKeys, provider]);
  const tools = useMemo(() => toolsNotSessions(offeredTools, (people ?? []).map((person) => person.session)), [offeredTools, people]);
  const names = useMemo(() => [...mentionNames((people ?? []).map((person) => person.session)), ...tools.map((tool) => tool.name)], [people, tools]);
  const mentioning = shellMode || (!names.length && !paths) ? null : mentionAt(value, Math.min(caret, value.length), names);
  const typing: { start: number; typed: string; end?: number } | null = mentioning ? { start: mentioning.start, end: mentioning.end, typed: `@${mentioning.typed}` }
    : shellMode ? null : commandAt(value, Math.min(caret, value.length));
  const typed = typing?.typed;
  const offering = !dismissed && focused && typed !== undefined;
  // what follows the "@", a quoted path without its quote
  const found = usePathMentions(paths, offering && (typed.startsWith('@"') || /^@\S*$/.test(typed)) ? typed.slice(1).replace(/^"/, '') : null);
  const root = folderName(cwd ?? (paths && 'cwd' in paths ? paths.cwd : ''));
  const suggestions = useMemo((): Suggestion[] => {
    if (!offering) return [];
    if (typed.startsWith('@')) {
      // a quote opens a path: a session's name is never quoted
      const named = typed.startsWith('@"') ? [] : mentionSuggestions(people ?? [], tools, typed.slice(1));
      return [...named, ...pathSuggestions(found, root)].slice(0, MAX_SUGGESTIONS);
    }
    return commandSuggestions(commands, typed).slice(0, MAX_SUGGESTIONS).map((command): Suggestion => {
      const whole = `/${typedName(command)}`;
      const aside = agentLabel && agentCommands?.some((each) => each.name === command.name) ? agentCommandMark(command.name, agentLabel) : undefined;
      return { key: whole, label: whole, aside, hint: command.argumentHint, description: command.description, insert: `${whole} `, whole };
    });
  }, [commands, people, tools, typed, offering, found, root, agentLabel, agentCommands]);
  const current = suggestions[Math.min(active, suggestions.length - 1)];
  const readsPaths = !!paths;
  const marks = useMemo((): Mark[] => {
    if (shellMode || !value.includes('@')) return [];
    const named = findMentions(value, names).map((mention): Mark => {
      const tool = tools.find((each) => each.name.toLowerCase() === mention.name.toLowerCase());
      return { start: mention.start, end: mention.end, ...(tool ? { is: 'tool', logo: tool.shownLogo } : { is: 'session' }) };
    });
    const files = (readsPaths ? findPathMentions(value) : []).filter((path) => !named.some((each) => each.start === path.start));
    return [...named, ...files.map(({ start, end, folder }): Mark => ({ start, end, is: 'file', logo: folder ? 'folder' : 'file' }))].sort((a, b) => a.start - b.start);
  }, [value, names, tools, readsPaths, shellMode]);
  const overlay = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => { if (overlay.current && area.current) overlay.current.scrollTop = area.current.scrollTop; });
  const marked = marks.length > 0;
  useLayoutEffect(() => {
    const copy = overlay.current, source = area.current;
    if (!marked || !copy || !source) return;
    const match = () => {
      const look = getComputedStyle(source);
      for (const property of MIRRORED) copy.style.setProperty(property, look.getPropertyValue(property));
      const box = source.getBoundingClientRect(), frame = copy.parentElement!.getBoundingClientRect();
      copy.style.setProperty('left', `${box.left - frame.left - copy.parentElement!.clientLeft}px`);
      copy.style.setProperty('top', `${box.top - frame.top - copy.parentElement!.clientTop}px`);
      copy.style.setProperty('width', `${box.width}px`);
      copy.style.setProperty('height', `${box.height}px`);
    };
    match();
    const observer = new ResizeObserver(match);
    observer.observe(source);
    return () => observer.disconnect();
  }, [marked]);
  const listId = `${id}-commands`;
  // in the top layer, as wide as the field: out of the clipping of the launcher and the detail, never cut off
  usePanelAbove(!!current, field, list, true);

  useEffect(() => {
    list.current?.querySelector('[data-active="true"]')?.scrollIntoView({ block: 'nearest' });
  }, [active]);

  const edit = (next: string, at?: number) => {
    onChange(next);
    if (at !== undefined) setCaret(at);
    setActive(0);
    setDismissed(false);
  };
  /**
   * What is typed under the caret becomes the command, the session or the path chosen, followed by a space but for a
   * folder (its content is offered next), and the caret goes after it (inside the quotes of a quoted folder).
   */
  const complete = (suggestion: Suggestion) => {
    if (!typing) return;
    const inserted = suggestion.insert;
    const end = typing.end ?? typing.start + typing.typed.length;
    const at = typing.start + (suggestion.caret ?? inserted.length);
    const rest = value.slice(end);
    edit(value.slice(0, typing.start) + inserted + (inserted.endsWith(' ') ? rest.replace(/^ /, '') : rest), at);
    requestAnimationFrame(() => area.current?.setSelectionRange(at, at));
  };
  const track = (e: React.SyntheticEvent<HTMLTextAreaElement>) => setCaret(e.currentTarget.selectionStart + (shellMode ? 1 : 0));

  const [recalled, setRecalled] = useState<number | null>(null);
  const goThrough = (field: HTMLTextAreaElement, back: boolean): boolean => {
    if (!sent || field.selectionStart !== field.selectionEnd) return false;
    const found = recall(sent(), recalled, { text: value, caret: field.selectionStart + (shellMode ? value.length - shown.length : 0) }, back);
    if (!found) return false;
    const text = found === 'empty' ? '' : found.text;
    const at = back && text.includes('\n') ? 0 : text.length;
    setRecalled(found === 'empty' ? null : found.at);
    edit(text, at);
    setDismissed(true);
    requestAnimationFrame(() => area.current?.setSelectionRange(at, at));
    return true;
  };

  const phone = usePhone();
  const sendKey = useSessions((s) => s.preferences.sendKey);
  const onKeyDown = (e: React.KeyboardEvent<HTMLTextAreaElement>) => {
    if (e.nativeEvent.isComposing) return;
    if (offered && e.key === 'Tab' && !e.shiftKey) {
      e.preventDefault();
      edit(offered, offered.length);
      requestAnimationFrame(() => area.current?.setSelectionRange(offered.length, offered.length));
      return;
    }
    if (current) {
      if (e.key === 'ArrowDown') { e.preventDefault(); setActive((index) => Math.min(index + 1, suggestions.length - 1)); return; }
      if (e.key === 'ArrowUp') { e.preventDefault(); setActive((index) => Math.max(index - 1, 0)); return; }
      if (e.key === 'Escape') { e.preventDefault(); e.stopPropagation(); setDismissed(true); return; }
      // Enter on a name already typed in full sends it; otherwise Tab and Enter complete the name
      if (e.key === 'Tab' || (e.key === 'Enter' && !e.shiftKey && !e.metaKey && !e.ctrlKey && typing?.typed !== current.whole)) { e.preventDefault(); complete(current); return; }
    }
    const plain = !e.shiftKey && !e.altKey && !e.metaKey && !e.ctrlKey;
    if (plain && (e.key === 'ArrowUp' || e.key === 'ArrowDown') && goThrough(e.currentTarget, e.key === 'ArrowUp')) { e.preventDefault(); return; }
    if (onCut && e.key === 'Enter' && e.shiftKey && (e.metaKey || e.ctrlKey)) { e.preventDefault(); onCut(); return; }
    if (shellMode && e.key === 'Backspace' && e.currentTarget.selectionStart === 0 && e.currentTarget.selectionEnd === 0) { e.preventDefault(); edit(shown); return; }
    // on a phone the return key adds a line, like in Messages: the send button sends
    if (e.key === 'Enter' && !e.shiftKey && !phone && (sendKey === 'enter' || e.metaKey || e.ctrlKey)) { e.preventDefault(); onSubmit(); }
  };

  return (
    <>
      <label className="cp-sr-only" htmlFor={id}>{label}</label>
      {current && (
        <ul id={listId} ref={list} role="listbox" className="cp-composer__commands cp-popup" data-tiled={suggestions.some((suggestion) => suggestion.face || suggestion.logo) || undefined} popover="manual" aria-label={t.common.commandField.commands}>
          {suggestions.map((suggestion, index) => (
            <li
              key={suggestion.key} id={`${listId}-${index}`} role="option" aria-selected={suggestion === current} data-active={suggestion === current} data-face={!!suggestion.face} data-path={!!suggestion.icon} data-tool={!!suggestion.logo}
              onMouseDown={(e) => e.preventDefault()} onClick={() => complete(suggestion)}
            >
              {suggestion.agent && <AgentMark name={suggestion.agent.name} about={[suggestion.agent.job]} />}
              {suggestion.face && !suggestion.agent && <SessionPin session={suggestion.face} resting={suggestion.face.resting} tile />}
              {suggestion.logo && <span className="cp-tool-logo" aria-hidden="true"><ToolMark id={suggestion.logo} small /></span>}
              {suggestion.icon === 'folder' && <FolderIcon />}
              {suggestion.icon === 'file' && <FileIcon />}
              <strong>{suggestion.label.startsWith('@') ? <><span className="cp-at">@</span>{suggestion.label.slice(1)}</> : suggestion.label}{suggestion.aside && <span className="cp-composer__aside"> - {suggestion.aside}</span>}</strong>
              {suggestion.hint && <span className="cp-muted"> {suggestion.hint}</span>}
              {suggestion.description && <span className="cp-palette__description">{suggestion.description}</span>}
            </li>
          ))}
        </ul>
      )}
      <div ref={field} className="cp-command-field" data-shell={shellMode} data-marked={marks.length > 0}>
        {shellMode && <span className="cp-command-field__prompt" aria-hidden="true">!</span>}
        <textarea
          id={id} ref={area} value={shown} rows={rows} data-composer data-command={value.startsWith('/')}
          aria-autocomplete="list" aria-controls={current ? listId : undefined} aria-activedescendant={current ? `${listId}-${suggestions.indexOf(current)}` : undefined}
          placeholder={offered ?? placeholder} data-suggested={!!offered} onChange={(e) => edit(shellMode ? `!${e.target.value.replace(/^ +/, '')}` : e.target.value, e.target.selectionStart)} onKeyDown={onKeyDown} onPaste={onPaste}
          onSelect={track} onFocus={() => setFocused(true)} onBlur={() => setFocused(false)}
          onScroll={(e) => { if (overlay.current) overlay.current.scrollTop = e.currentTarget.scrollTop; }}
        />
        {marks.length > 0 && (
          <div ref={overlay} className="cp-command-field__marks" aria-hidden="true">
            {marks.map((mark, index) => <span key={mark.start}>{value.slice(index ? marks[index - 1].end : 0, mark.start)}<mark data-is={mark.is} style={mark.logo ? { '--mention': toolTint(mark.logo) } as CSSProperties : undefined}><span className="cp-at">{mark.logo && <ToolMark id={mark.logo} small />}@</span>{value.slice(mark.start + 1, mark.end)}</mark></span>)}
            {value.slice(marks.at(-1)!.end)}
            {/* a last empty line keeps its height, as in the field */}
            {'\u200b'}
          </div>
        )}
      </div>
    </>
  );
});
