import { Fragment, useEffect, useMemo, useState, type ReactNode } from 'react';
import type { Preferences, SessionInfo } from '../../shared/protocol.ts';
import { isSavedTag, MAX_SAVED_TAGS, MAX_TAG, type SavedTag } from '../../shared/tags.ts';
import { MAX_SECTION_NAME } from '../../shared/list-sections.ts';
import {
  MAX_BRANCH, MAX_RULES, RULE_ACTION_KINDS, RULE_CONDITION_KINDS, RULE_PR_STATES, RULE_PR_TARGETS, RULE_RUN_STATES, RULE_TEXT_FIELDS, ruleId, ruleReach, seenRepos, statusRowOf, statusRows,
  type RuleAction, type RuleActionKind, type RuleCondition, type RuleConditionKind, type StatusGroup, type TagRule, type TagRules as Rules,
} from '../../shared/tag-rules.ts';
import { t } from '../i18n/index.ts';
import { homeRelative } from '../lib/format.ts';
import { useSessions } from '../state/sessions.ts';
import { ChevronUpIcon, FolderIcon, HandIcon, InboxIcon, PencilIcon, PlusIcon, PullRequestIcon, RemoveIcon, SearchIcon, TypeIcon } from './Icons.tsx';
import { Switch } from './Switch.tsx';
import { CreateButton, GroupAction } from './Group.tsx';
import { SureButton } from './Sure.tsx';
import { useTagHues } from './useTagHues.ts';

type Draft = Pick<TagRule, 'when' | 'actions'>;
type Editing = { at: 'new' } | { at: 'rule' | 'row'; id: string };

const relative = (folder: string) => homeRelative(folder);
const lastPart = (folder: string) => folder.split('/').filter(Boolean).pop() ?? folder;
const copy = <T,>(value: T): T => JSON.parse(JSON.stringify(value));
const NEW = '__new';
const isOffered = (target: string): target is (typeof RULE_PR_TARGETS)[number] => RULE_PR_TARGETS.some((each) => each === target);
const targetName = (target: string) => (isOffered(target) ? t.settings.rules.prTargets[target] : target || '…');

function blankCondition(kind: RuleConditionKind): RuleCondition {
  if (kind === 'repo') return { kind, repos: [] };
  if (kind === 'text') return { kind, text: '', fields: [...RULE_TEXT_FIELDS] };
  if (kind === 'pr') return { kind, state: 'open', target: 'main' };
  return { kind, state: 'working' };
}

function ready(draft: Draft) {
  if (!draft.actions.length || draft.actions.some((action) => !action.value.trim())) return false;
  return draft.when.length > 0 && draft.when.every((condition) => (condition.kind === 'text' ? !!condition.text.trim() && condition.fields.length > 0 : condition.kind === 'repo' ? condition.repos.length > 0 : condition.kind === 'pr' ? condition.state === 'none' || condition.state === 'shipped' || !!condition.target.trim() : true));
}

function TagChip({ name }: { name: string }) {
  const [hue] = useTagHues()([name]);
  return <span className="cp-tag cp-rules__tag" data-hue={hue}>{name}</span>;
}

function SectionChip({ name }: { name: string }) {
  return <span className="cp-rules__section"><InboxIcon />{name}</span>;
}

const Word = ({ children }: { children: ReactNode }) => <span className="cp-rules__word">{children}</span>;
const Value = ({ children }: { children: ReactNode }) => <code className="cp-rules__value">{children}</code>;

function Condition({ condition }: { condition: RuleCondition }) {
  const words = t.settings.rules.sentence;
  if (condition.kind === 'text') {
    const fields = condition.fields.map((field) => words.fields[field]);
    const list = fields.length > 1 ? `${fields.slice(0, -1).join(', ')} ${words.or} ${fields.at(-1)}` : fields[0] ?? words.nothing;
    return <><span>{list}</span><Word>{words.contains}</Word><Value>{condition.text || '…'}</Value></>;
  }
  if (condition.kind === 'repo') {
    return (
      <>
        <Word>{words.repoIs}</Word>
        {condition.repos.length ? condition.repos.map((entry, index) => <Fragment key={entry}>{index > 0 && <Word>{words.or}</Word>}<Value>{relative(entry)}</Value></Fragment>) : <Value>…</Value>}
      </>
    );
  }
  if (condition.kind === 'pr') {
    if (condition.state === 'none') return <Word>{words.noPr}</Word>;
    return <><Word>{words.pr}</Word><span>{words.prStates[condition.state]}</span>{condition.state !== 'shipped' && condition.target !== 'any' && <><Word>{words.to}</Word><span>{targetName(condition.target)}</span></>}</>;
  }
  return <><Word>{words.runIs}</Word><span>{words.runStates[condition.state]}</span></>;
}

function Action({ action }: { action: RuleAction }) {
  const words = t.settings.rules.sentence;
  if (!action.value) return <Value>…</Value>;
  if (action.kind === 'section') return <><Word>{words.section}</Word><SectionChip name={action.value} /></>;
  if (action.kind === 'remove') return <><Word>{words.removes}</Word><TagChip name={action.value} /></>;
  return <TagChip name={action.value} />;
}

function Sentence({ rule }: { rule: Draft }) {
  const words = t.settings.rules.sentence;
  return (
    <>
      <Word>{words.if}</Word>
      {rule.when.map((condition, index) => <Fragment
        // biome-ignore lint/suspicious/noArrayIndexKey: a condition is its place in the rule
        key={`${index}${condition.kind}`}>{index > 0 && <Word>{words.and}</Word>}<Condition condition={condition} /></Fragment>)}
      <span className="cp-rules__arrow" aria-hidden="true">→</span>
      {rule.actions.map((action, index) => <Fragment
        // biome-ignore lint/suspicious/noArrayIndexKey: an action is its place in the rule
        key={`${index}${action.kind}`}>{index > 0 && <span className="cp-rules__plus">+</span>}<Action action={action} /></Fragment>)}
    </>
  );
}

function RepoPicker({ value, onChange, subjects }: { value: string[]; onChange: (repos: string[]) => void; subjects: readonly SessionInfo[] }) {
  const words = t.settings.rules;
  const [query, setQuery] = useState('');
  const [other, setOther] = useState('');
  const folders = useMemo(() => seenRepos(subjects), [subjects]);
  const known = new Set(folders.flatMap((folder) => [folder.folder, ...folder.repos.map((repo) => repo.main)]));
  const typed = value.filter((entry) => !known.has(entry));
  const wanted = query.trim().toLocaleLowerCase();
  const shown = folders.map((folder) => ({ ...folder, repos: folder.repos.filter((repo) => !wanted || relative(repo.main).toLocaleLowerCase().includes(wanted)) })).filter((folder) => folder.repos.length);
  const toggle = (entry: string, folder?: string, children: readonly string[] = []) => {
    if (value.includes(entry)) { onChange(value.filter((each) => each !== entry)); return; }
    onChange([...value.filter((each) => !children.includes(each) && each !== folder), entry]);
  };
  const addOther = () => {
    const path = other.trim();
    if (path && !value.includes(path)) onChange([...value, path]);
    setOther('');
  };
  const item = (entry: string, label: ReactNode, count: number | null, options: { parent?: boolean; covered?: boolean; onClick: () => void }) => (
    <button key={entry} type="button" role="checkbox" className="cp-rules__repo" aria-checked={value.includes(entry) || options.covered} data-parent={options.parent || undefined} data-covered={(options.covered && !value.includes(entry)) || undefined} onClick={options.onClick}>
      <span className="cp-tag-picker__check" aria-hidden="true" />
      <span className="cp-rules__repo-name">{label}</span>
      {count !== null && <span className="cp-rules__count">{count}</span>}
    </button>
  );
  return (
    <div className="cp-rules__repos">
      <label className="cp-rules__repos-search">
        <SearchIcon />
        <input type="search" value={query} onChange={(e) => setQuery(e.target.value)} placeholder={words.repoFilter} aria-label={words.repoFilter} spellCheck={false} />
      </label>
      <div className="cp-rules__repos-list">
        {typed.map((entry) => item(entry, <code>{relative(entry)}</code>, null, { onClick: () => onChange(value.filter((each) => each !== entry)) }))}
        {shown.map((folder) => {
          const children = folder.repos.map((repo) => repo.main);
          const covered = value.includes(folder.folder);
          return (
            <Fragment key={folder.folder}>
              {item(folder.folder, <>{relative(folder.folder)}<small>{words.wholeFolder}</small></>, folder.count, { parent: true, onClick: () => toggle(folder.folder, undefined, children) })}
              {folder.repos.map((repo) => item(repo.main, <>{lastPart(repo.main)}{repo.copies > 0 && <small>{words.copies(repo.copies)}</small>}</>, repo.count, { covered, onClick: () => toggle(repo.main, folder.folder) }))}
            </Fragment>
          );
        })}
        {!shown.length && !typed.length && (
          <p className="cp-rules__repos-empty"><strong>{folders.length ? words.noMatch : words.noRepo}</strong>{folders.length ? words.noMatchHint : words.noRepoHint}</p>
        )}
      </div>
      <div className="cp-rules__repos-other">
        <input value={other} onChange={(e) => setOther(e.target.value)} onKeyDown={(e) => { if (e.key === 'Enter') { e.preventDefault(); addOther(); } }} placeholder={words.repoOther} aria-label={words.repoOther} spellCheck={false} autoCapitalize="none" />
        <button type="button" className="cp-button" disabled={!other.trim()} onClick={addOther}>{words.add}</button>
      </div>
    </div>
  );
}

function ConditionEditor({ condition, onChange, onRemove, subjects }: { condition: RuleCondition; onChange: (next: RuleCondition) => void; onRemove?: () => void; subjects: readonly SessionInfo[] }) {
  const words = t.settings.rules;
  return (
    <div className="cp-rules__condition">
      <div className="cp-rules__condition-head">
        <div className="cp-rules__condition-line">
          <select value={condition.kind} aria-label={words.when} onChange={(e) => onChange(blankCondition(e.target.value as RuleConditionKind))}>
            {RULE_CONDITION_KINDS.map((kind) => <option key={kind} value={kind}>{words.kinds[kind]}</option>)}
          </select>
          {condition.kind === 'text' && (
            <>
              <span className="cp-rules__word">{words.contains}</span>
              <input className="cp-rules__text" value={condition.text} maxLength={80} placeholder={words.textPlaceholder} aria-label={words.contains} spellCheck={false} onChange={(e) => onChange({ ...condition, text: e.target.value })} />
            </>
          )}
          {condition.kind === 'pr' && (
            <>
              <select value={condition.state} aria-label={words.kinds.pr} onChange={(e) => onChange({ ...condition, state: e.target.value as typeof condition.state })}>
                {RULE_PR_STATES.map((state) => <option key={state} value={state}>{words.prStates[state]}</option>)}
              </select>
              {condition.state !== 'none' && condition.state !== 'shipped' && (
                <>
                  <span className="cp-rules__word">{words.to}</span>
                  <select value={isOffered(condition.target) ? condition.target : NEW} aria-label={words.to} onChange={(e) => onChange({ ...condition, target: e.target.value === NEW ? '' : e.target.value })}>
                    {RULE_PR_TARGETS.map((target) => <option key={target} value={target}>{words.prTargets[target]}</option>)}
                    <option value={NEW}>{words.otherBranch}</option>
                  </select>
                  {!isOffered(condition.target) && (
                    <input className="cp-rules__text" value={condition.target} maxLength={MAX_BRANCH} placeholder={words.branchName} aria-label={words.branchName} spellCheck={false} autoCapitalize="none" onChange={(e) => onChange({ ...condition, target: e.target.value })} />
                  )}
                </>
              )}
            </>
          )}
          {condition.kind === 'run' && (
            <select value={condition.state} aria-label={words.kinds.run} onChange={(e) => onChange({ ...condition, state: e.target.value as typeof condition.state })}>
              {RULE_RUN_STATES.map((state) => <option key={state} value={state}>{words.runStates[state]}</option>)}
            </select>
          )}
        </div>
        {onRemove && <button type="button" className="cp-icon-button cp-rules__remove" data-size="small" aria-label={words.removeCondition} title={words.removeCondition} onClick={onRemove}><RemoveIcon /></button>}
      </div>
      {condition.kind === 'text' && (
        <div className="cp-rules__fields">
          <span className="cp-rules__hint">{words.in}</span>
          <div className="cp-segmented" role="group" aria-label={words.in}>
            {RULE_TEXT_FIELDS.map((field) => {
              const on = condition.fields.includes(field);
              return <button key={field} type="button" aria-pressed={on} onClick={() => onChange({ ...condition, fields: on ? condition.fields.filter((each) => each !== field) : [...condition.fields, field] })}>{words.fields[field]}</button>;
            })}
          </div>
        </div>
      )}
      {condition.kind === 'repo' && (
        <>
          <RepoPicker value={condition.repos} onChange={(repos) => onChange({ ...condition, repos })} subjects={subjects} />
          <span className="cp-rules__hint">{words.repoHint}</span>
        </>
      )}
    </div>
  );
}

function ActionEditor({ action, onChange, onRemove, tags, sections }: { action: RuleAction; onChange: (next: RuleAction) => void; onRemove?: () => void; tags: readonly string[]; sections: readonly string[] }) {
  const words = t.settings.rules;
  const [naming, setNaming] = useState(false);
  const known = action.kind === 'section' ? sections : tags;
  const options = action.value && !known.includes(action.value) ? [...known, action.value] : known;
  const finish = (name: string) => { setNaming(false); if (name.trim()) onChange({ ...action, value: name.trim() }); };
  return (
    <div className="cp-rules__action">
      <select value={action.kind} aria-label={words.outcome} onChange={(e) => onChange({ kind: e.target.value as RuleActionKind, value: '' })}>
        {RULE_ACTION_KINDS.map((kind) => <option key={kind} value={kind}>{words.actions[kind]}</option>)}
      </select>
      {naming ? (
        <input autoFocus maxLength={action.kind === 'section' ? MAX_SECTION_NAME : MAX_TAG} placeholder={action.kind === 'section' ? words.sectionName : words.tagName} aria-label={action.kind === 'section' ? words.sectionName : words.tagName}
          onBlur={(e) => finish(e.target.value)} onKeyDown={(e) => { if (e.key === 'Enter') { e.preventDefault(); finish(e.currentTarget.value); } if (e.key === 'Escape') { e.stopPropagation(); setNaming(false); } }} />
      ) : (
        <select value={action.value} aria-label={words.actions[action.kind]} onChange={(e) => (e.target.value === NEW ? setNaming(true) : onChange({ ...action, value: e.target.value }))}>
          <option value="" disabled>{words.pick}</option>
          {options.map((name) => <option key={name} value={name}>{name}</option>)}
          <option value={NEW}>{action.kind === 'section' ? words.newSection : words.newTag}</option>
        </select>
      )}
      {onRemove ? <button type="button" className="cp-icon-button cp-rules__remove" data-size="small" aria-label={words.removeAction} title={words.removeAction} onClick={onRemove}><RemoveIcon /></button> : <span />}
    </div>
  );
}

function PreviewItem({ session, skipped }: { session: SessionInfo; skipped?: boolean }) {
  const link = session.pullRequests?.at(-1);
  const where = session.repo ? lastPart(session.repo.main) : t.settings.rules.preview.noRepo;
  const more = link ? ` · PR #${link.number}${link.base ? ` → ${link.base}` : ''}` : session.repo?.branch ? ` · ${session.repo.branch}` : '';
  return (
    <div className="cp-rules__preview-item" data-skipped={skipped || undefined}>
      <span className="cp-rules__preview-title">{session.title || session.name}</span>
      <span className="cp-rules__preview-meta">{where}{more}</span>
    </div>
  );
}

function Preview({ draft, rules, subjects }: { draft: Draft & { id?: string }; rules: Rules; subjects: readonly SessionInfo[] }) {
  const words = t.settings.rules.preview;
  const reach = (session: SessionInfo) => ruleReach(rules, draft, session, relative);
  const touched = subjects.filter((session) => reach(session) === 'yes');
  const above = subjects.filter((session) => reach(session) === 'above');
  const manual = subjects.filter((session) => reach(session) === 'manual');
  const waiting = draft.when.some((condition) => condition.kind === 'repo') ? subjects.filter((session) => !session.repo).length : 0;
  return (
    <div className="cp-rules__preview" aria-live="polite">
      <div className="cp-rules__preview-head"><b>{touched.length}</b>{words.touched(touched.length)}</div>
      {touched.length || manual.length || above.length ? (
        <div className="cp-rules__preview-list">
          {touched.slice(0, 8).map((session) => <PreviewItem key={session.id} session={session} />)}
          {touched.length > 8 && <span className="cp-rules__hint">{t.settings.rules.more(touched.length - 8)}</span>}
          {above.length > 0 && <span className="cp-rules__preview-sub">{words.above}</span>}
          {above.slice(0, 4).map((session) => <PreviewItem key={session.id} session={session} skipped />)}
          {manual.length > 0 && <span className="cp-rules__preview-sub">{words.manual}</span>}
          {manual.slice(0, 4).map((session) => <PreviewItem key={session.id} session={session} skipped />)}
        </div>
      ) : (
        <div className="cp-rules__preview-empty"><SearchIcon /><strong>{words.none}</strong>{words.noneHint}</div>
      )}
      {waiting > 0 && <span className="cp-rules__hint">{words.waiting(waiting)}</span>}
    </div>
  );
}

function RuleEditor({ title, id, rules, initial, saveLabel, onCancel, onSave, subjects, tags, sections }: {
  title: string; id?: string; rules: Rules; initial: Draft; saveLabel: string; onCancel: () => void; onSave: (draft: Draft) => void; subjects: readonly SessionInfo[]; tags: readonly string[]; sections: readonly string[];
}) {
  const words = t.settings.rules;
  const [draft, setDraft] = useState<Draft>(() => copy(initial));
  const setCondition = (index: number, next: RuleCondition | null) => setDraft((current) => ({ ...current, when: next ? current.when.map((each, at) => (at === index ? next : each)) : current.when.filter((_, at) => at !== index) }));
  const setAction = (index: number, next: RuleAction | null) => setDraft((current) => ({ ...current, actions: next ? current.actions.map((each, at) => (at === index ? next : each)) : current.actions.filter((_, at) => at !== index) }));
  const nextKind = (): RuleConditionKind => (['pr', 'text', 'repo', 'run'] as const).find((kind) => !draft.when.some((condition) => condition.kind === kind)) ?? 'text';
  return (
    <div className="cp-rules__editor" onKeyDown={(e) => { if (e.key === 'Escape' && !(e.target instanceof HTMLInputElement && e.target.value)) { e.stopPropagation(); onCancel(); } }}>
      <div className="cp-rules__editor-head">
        <strong>{title}</strong>
        <span className="cp-rules__spacer" />
        <button type="button" className="cp-button" data-variant="quiet" onClick={onCancel}>{words.cancel}</button>
        <button type="button" className="cp-button" data-variant="primary" disabled={!ready(draft)} onClick={() => onSave(draft)}>{saveLabel}</button>
      </div>
      <div className="cp-rules__editor-body">
        <div className="cp-rules__form">
          <div className="cp-rules__step">
            <span className="cp-rules__label"><b>1.</b>{words.when}</span>
            {draft.when.map((condition, index) => (
              // biome-ignore lint/suspicious/noArrayIndexKey: a condition is its place in the rule, its fields change as they are typed
              <Fragment key={`${index}${condition.kind}`}>
                {index > 0 && <span className="cp-rules__and">{words.and}</span>}
                <ConditionEditor condition={condition} subjects={subjects} onChange={(next) => setCondition(index, next)} onRemove={draft.when.length > 1 ? () => setCondition(index, null) : undefined} />
              </Fragment>
            ))}
            <button type="button" className="cp-button cp-rules__add-line" data-variant="quiet" onClick={() => setDraft((current) => ({ ...current, when: [...current.when, blankCondition(nextKind())] }))}><PlusIcon />{words.addCondition}</button>
          </div>
          <div className="cp-rules__step">
            <span className="cp-rules__label"><b>2.</b>{words.outcome}</span>
            <div className="cp-rules__actions-list">
              {draft.actions.map((action, index) => (
                // biome-ignore lint/suspicious/noArrayIndexKey: an action is its place in the rule, its value changes as it is picked
                <ActionEditor key={`${index}${action.kind}`} action={action} tags={tags} sections={sections} onChange={(next) => setAction(index, next)} onRemove={draft.actions.length > 1 ? () => setAction(index, null) : undefined} />
              ))}
            </div>
            <button type="button" className="cp-button cp-rules__add-line" data-variant="quiet" onClick={() => setDraft((current) => ({ ...current, actions: [...current.actions, { kind: 'add', value: '' }] }))}><PlusIcon />{words.addAction}</button>
          </div>
          <div className="cp-rules__summary"><Sentence rule={draft} /></div>
        </div>
        <Preview draft={{ ...draft, id }} rules={rules} subjects={subjects} />
      </div>
    </div>
  );
}

function StatusColumns({ group, subjects }: { group: StatusGroup; subjects: readonly SessionInfo[] }) {
  const words = t.settings.rules;
  return (
    <div className="cp-rules__columns">
      {group.rows.map((row) => {
        const list = subjects.filter((session) => statusRowOf(group, session, relative) === row);
        const tag = row.actions.find((action) => action.kind === 'add');
        const section = row.actions.find((action) => action.kind === 'section');
        return (
          <div key={row.id} className="cp-rules__column">
            <div className="cp-rules__column-head">{tag ? <TagChip name={tag.value} /> : section && <SectionChip name={section.value} />}<span className="cp-rules__count">{list.length}</span></div>
            {tag && section && <span className="cp-rules__column-sub">{words.andSection(section.value)}</span>}
            {list.length ? list.slice(0, 4).map((session) => <span key={session.id} className="cp-rules__column-item">{session.title || session.name}</span>) : <span className="cp-rules__column-none">{words.noneYet}</span>}
            {list.length > 4 && <span className="cp-rules__column-none">{words.more(list.length - 4)}</span>}
          </div>
        );
      })}
    </div>
  );
}

function ScopeSelect({ value, onChange, subjects }: { value: string[]; onChange: (repos: string[]) => void; subjects: readonly SessionInfo[] }) {
  const words = t.settings.rules;
  const folders = seenRepos(subjects);
  const options = [...new Set([...folders.flatMap((folder) => [folder.folder, ...folder.repos.map((repo) => repo.main)]), ...value])];
  return (
    <label className="cp-rules__scope">
      {words.scope}
      <select value={value[0] ?? ''} onChange={(e) => onChange(e.target.value ? [e.target.value] : [])}>
        <option value="">{words.allRepos}</option>
        {options.map((entry) => <option key={entry} value={entry}>{relative(entry)}</option>)}
      </select>
    </label>
  );
}

export function TagRules({ value, savedTags, onChange }: { value: Rules; savedTags: readonly SavedTag[]; onChange: (changes: Partial<Preferences>) => void }) {
  const words = t.settings.rules;
  const sessions = useSessions((s) => s.sessions);
  const listSections = useSessions((s) => s.preferences.listSections);
  const ruleDraft = useSessions((s) => s.ruleDraft);
  const subjects = useMemo(() => Object.values(sessions).filter((session) => !session.team), [sessions]);
  const [editing, setEditing] = useState<Editing | null>(null);
  const [initial, setInitial] = useState<Draft | null>(null);
  const [templateOpen, setTemplateOpen] = useState(false);
  const [templateScope, setTemplateScope] = useState<string[]>([]);
  const [templateSections, setTemplateSections] = useState(true);
  const tags = [...new Set([...savedTags.map((tag) => tag.name), ...(value.status?.rows ?? []).flatMap((row) => row.actions.filter((action) => action.kind !== 'section').map((action) => action.value))])];
  const sections = (listSections?.sections ?? []).map((section) => section.name);

  const open = (next: Editing, draft: Draft) => { setEditing(next); setInitial(draft); setTemplateOpen(false); };
  const close = () => { setEditing(null); setInitial(null); };

  useEffect(() => {
    if (!ruleDraft) return;
    useSessions.setState({ ruleDraft: null });
    const when: RuleCondition[] = [
      ...(ruleDraft.repo ? [{ kind: 'repo' as const, repos: [ruleDraft.repo] }] : []),
      ...(ruleDraft.branch ? [{ kind: 'text' as const, text: ruleDraft.branch, fields: ['branch' as const] }] : []),
    ];
    const statusTags = new Set((value.status?.rows ?? []).flatMap((row) => row.actions.map((action) => action.value)));
    const kept = ruleDraft.tags.filter((tag) => !statusTags.has(tag));
    const actions: RuleAction[] = kept.length ? kept.map((tag) => ({ kind: 'add', value: tag })) : [{ kind: 'add', value: '' }];
    setEditing({ at: 'new' });
    setInitial({ when: when.length ? when : [blankCondition('repo')], actions });
    setTemplateOpen(false);
  }, [ruleDraft, value.status]);

  const save = (next: Rules, actions: readonly RuleAction[] = []) => {
    const added = [...new Set(actions.filter((action) => action.kind === 'add').map((action) => action.value))].filter((tag) => !isSavedTag(savedTags, tag));
    onChange({ tagRules: next, ...(added.length ? { savedTags: [...savedTags, ...added.map((tag) => ({ name: tag, hint: '' }))].slice(0, MAX_SAVED_TAGS) } : {}) });
  };

  const saveDraft = (draft: Draft) => {
    if (!editing) return;
    if (editing.at === 'new') save({ ...value, rules: [...value.rules, { id: ruleId(), on: true, ...draft }] }, draft.actions);
    else if (editing.at === 'rule') save({ ...value, rules: value.rules.map((rule) => (rule.id === editing.id ? { ...rule, ...draft } : rule)) }, draft.actions);
    else if (value.status) save({ ...value, status: { ...value.status, rows: value.status.rows.map((row) => (row.id === editing.id ? { ...row, ...draft } : row)) } }, draft.actions);
    close();
  };

  const editor = (title: string, saveLabel: string) => initial && (
    <RuleEditor title={title} id={editing && editing.at !== 'new' ? editing.id : undefined} rules={value} initial={initial} saveLabel={saveLabel} onCancel={close} onSave={saveDraft} subjects={subjects} tags={tags} sections={sections} />
  );

  const templateRows = useMemo(() => statusRows(templateSections), [templateSections]);
  const addStatus = () => {
    save({ ...value, status: { on: true, repos: templateScope, rows: templateRows } }, templateRows.flatMap((row) => row.actions));
    setTemplateOpen(false);
  };

  const status = value.status;
  const hits = (rule: TagRule) => subjects.filter((session) => ruleReach(value, rule, session, relative) === 'yes').length;
  const full = value.rules.length >= MAX_RULES;

  return (
    <div className="cp-rules">
      <div className="cp-rules__templates">
        <button type="button" className="cp-rules__template" disabled={!!status} onClick={() => { close(); setTemplateOpen(true); }}>
          <strong><PullRequestIcon />{words.templates.status.title}</strong>
          <span>{status ? words.templates.status.added : words.templates.status.text}</span>
        </button>
        <button type="button" className="cp-rules__template" disabled={full} onClick={() => open({ at: 'new' }, { when: [{ kind: 'text', text: '', fields: ['title', 'branch'] }], actions: [{ kind: 'add', value: '' }] })}>
          <strong><TypeIcon />{words.templates.ticket.title}</strong>
          <span>{words.templates.ticket.text}</span>
        </button>
        <button type="button" className="cp-rules__template" disabled={full} onClick={() => open({ at: 'new' }, { when: [blankCondition('repo')], actions: [{ kind: 'section', value: '' }] })}>
          <strong><FolderIcon />{words.templates.repo.title}</strong>
          <span>{words.templates.repo.text}</span>
        </button>
      </div>

      {templateOpen && !status && (
        <div className="cp-rules__editor">
          <div className="cp-rules__editor-head">
            <strong>{words.templates.status.title}</strong>
            <span className="cp-rules__spacer" />
            <button type="button" className="cp-button" data-variant="quiet" onClick={() => setTemplateOpen(false)}>{words.cancel}</button>
            <button type="button" className="cp-button" data-variant="primary" onClick={addStatus}>{words.add}</button>
          </div>
          <div className="cp-rules__template-body">
            {templateRows.map((row, index) => <div key={row.id} className="cp-rules__sentence"><span className="cp-rules__rank">{index + 1}</span><Sentence rule={row} /></div>)}
            <div className="cp-rules__template-options">
              <ScopeSelect value={templateScope} onChange={setTemplateScope} subjects={subjects} />
              <label className="cp-rules__box"><input type="checkbox" checked={templateSections} onChange={(e) => setTemplateSections(e.target.checked)} />{words.statusSections}</label>
            </div>
          </div>
        </div>
      )}

      {status && (
        <>
          <div className="cp-rules__subhead">{words.oneOf}</div>
          <div className="cp-rules__group">
            <div className="cp-rules__group-head">
              <Switch checked={status.on} label={words.toggleGroup} onChange={(on) => save({ ...value, status: { ...status, on } })} />
              <div className="cp-rules__group-title">
                <strong>{words.templates.status.title}</strong>
                <span className="cp-rules__chip">{words.oneAtATime}</span>
                <ScopeSelect value={status.repos} onChange={(repos) => save({ ...value, status: { ...status, repos } })} subjects={subjects} />
              </div>
              <span className="cp-rules__row-actions">
                <SureButton bare small label={words.removeGroup} ask={{ title: t.common.sure.group, said: t.common.sure.groupText, yes: t.common.sure.deleteYes, act: () => save({ rules: value.rules }) }} />
              </span>
            </div>
            {status.rows.map((row, index) => (editing?.at === 'row' && editing.id === row.id ? <Fragment key={row.id}>{editor(words.titles.row, words.save)}</Fragment> : (
              <div key={row.id} className="cp-rules__row" data-ranked data-off={!row.on || !status.on || undefined}>
                <Switch checked={row.on} label={words.toggle} onChange={(on) => save({ ...value, status: { ...status, rows: status.rows.map((each) => (each.id === row.id ? { ...each, on } : each)) } })} />
                <span className="cp-rules__rank">{index + 1}</span>
                <button type="button" className="cp-rules__sentence" onClick={() => open({ at: 'row', id: row.id }, copy(row))}><Sentence rule={row} /></button>
                <span className="cp-rules__hits">{words.hits(status.on ? subjects.filter((session) => statusRowOf(status, session, relative) === row).length : 0)}</span>
                <span className="cp-rules__row-actions">
                  <button type="button" className="cp-icon-button" data-size="small" aria-label={words.edit} title={words.edit} onClick={() => open({ at: 'row', id: row.id }, copy(row))}><PencilIcon /></button>
                </span>
              </div>
            )))}
            <p className="cp-rules__note">{words.statusNote}</p>
            <StatusColumns group={status} subjects={subjects} />
          </div>
        </>
      )}

      <GroupAction>
        <CreateButton label={words.newRule} disabled={full} pressed={editing?.at === 'new'} onClick={() => open({ at: 'new' }, { when: [blankCondition('repo')], actions: [{ kind: 'section', value: '' }] })} />
      </GroupAction>
      {(value.rules.length > 0 || editing?.at === 'new') && <div className="cp-rules__subhead">{words.yours}</div>}
      {editing?.at === 'new' && editor(words.titles.new, words.create)}
      {value.rules.map((rule, index) => (editing?.at === 'rule' && editing.id === rule.id ? <Fragment key={rule.id}>{editor(words.titles.rule, words.save)}</Fragment> : (
        <div key={rule.id} className="cp-rules__row" data-off={!rule.on || undefined}>
          <Switch checked={rule.on} label={words.toggle} onChange={(on) => save({ ...value, rules: value.rules.map((each) => (each.id === rule.id ? { ...each, on } : each)) })} />
          <button type="button" className="cp-rules__sentence" onClick={() => open({ at: 'rule', id: rule.id }, copy(rule))}><Sentence rule={rule} /></button>
          <span className="cp-rules__hits">{words.hits(rule.on ? hits(rule) : 0)}</span>
          <span className="cp-rules__row-actions">
            {index > 0 && <button type="button" className="cp-icon-button" data-size="small" aria-label={words.up} title={words.up} onClick={() => save({ ...value, rules: [...value.rules.slice(0, index - 1), rule, value.rules[index - 1], ...value.rules.slice(index + 1)] })}><ChevronUpIcon /></button>}
            <button type="button" className="cp-icon-button" data-size="small" aria-label={words.edit} title={words.edit} onClick={() => open({ at: 'rule', id: rule.id }, copy(rule))}><PencilIcon /></button>
            <SureButton bare small label={words.remove} ask={{ title: t.common.sure.rule, yes: t.common.sure.deleteYes, act: () => save({ ...value, rules: value.rules.filter((each) => each.id !== rule.id) }) }} />
          </span>
        </div>
      )))}
      {value.rules.length > 1 && <p className="cp-rules__note">{words.order}</p>}
      <p className="cp-rules__tip"><HandIcon /><span>{words.tip.before}<b>⋯</b>{words.tip.next}<b>{words.tip.action}</b>{words.tip.after}</span></p>
    </div>
  );
}
