// The editor of the file explorer, CodeMirror 6. Loaded only when a file is first opened (see FilesView), with the
// language of the file loaded by its name. Its colours come from the tokens: the highlighter only gives classes
// ("tok-keyword"…), styled in components.css.
import { autocompletion, closeBrackets, closeBracketsKeymap, completionKeymap } from '@codemirror/autocomplete';
import { defaultKeymap, history, historyKeymap, indentWithTab } from '@codemirror/commands';
import { bracketMatching, foldGutter, foldKeymap, indentOnInput, LanguageDescription, syntaxHighlighting } from '@codemirror/language';
import { languages } from '@codemirror/language-data';
import { highlightSelectionMatches, search, searchKeymap } from '@codemirror/search';
import { Compartment, EditorState } from '@codemirror/state';
import { drawSelection, EditorView, highlightActiveLine, highlightActiveLineGutter, keymap, lineNumbers } from '@codemirror/view';
import { classHighlighter } from '@lezer/highlight';
import { useEffect, useRef } from 'react';

/** `text` is read once: the editor is keyed by the parent when the text under it is replaced. `readOnly`: shown, not edited. */
export default function CodeEditor({ path, text, label, onChange, onSave, onLine, readOnly = false, goTo, onShown }: { /** the line the cursor goes to */ onLine?: (line: number) => void; path: string; text: string; label: string; /** the line to show, each time it is asked */ goTo?: { line: number; asked: number }; onShown?: () => void; onChange: (text: string) => void; onSave: () => void; readOnly?: boolean }) {
  const host = useRef<HTMLDivElement>(null);
  const editor = useRef<EditorView | null>(null);
  // the latest callbacks, without making a new editor for each
  const callbacks = useRef({ onChange, onSave, onLine, onShown });
  callbacks.current = { onChange, onSave, onLine, onShown };
  // biome-ignore lint/correctness/useExhaustiveDependencies: one editor per text, read once (the parent keys it)
  useEffect(() => {
    if (!host.current) return;
    const language = new Compartment();
    const view = new EditorView({
      parent: host.current,
      state: EditorState.create({
        doc: text,
        extensions: [
          lineNumbers(), highlightActiveLineGutter(), foldGutter(), history(), drawSelection(), indentOnInput(), bracketMatching(), closeBrackets(),
          autocompletion(), highlightActiveLine(), highlightSelectionMatches(), search({ top: true }), syntaxHighlighting(classHighlighter),
          EditorView.lineWrapping, language.of([]), EditorState.readOnly.of(readOnly), EditorView.editable.of(!readOnly),
          EditorView.contentAttributes.of({ 'aria-label': label }),
          keymap.of([
            { key: 'Mod-s', preventDefault: true, run: () => { callbacks.current.onSave(); return true; } },
            ...closeBracketsKeymap, ...defaultKeymap, ...searchKeymap, ...historyKeymap, ...foldKeymap, ...completionKeymap, indentWithTab,
          ]),
          EditorView.updateListener.of((update) => { if (update.docChanged) callbacks.current.onChange(update.state.doc.toString()); if (update.selectionSet) callbacks.current.onLine?.(update.state.doc.lineAt(update.state.selection.main.head).number); }),
        ],
      }),
    });
    editor.current = view;
    let current = true;
    LanguageDescription.matchFilename(languages, path.split('/').pop() ?? path)?.load().then((support) => {
      if (current) view.dispatch({ effects: language.reconfigure(support) });
    }, () => { /* left as plain text */ });
    return () => { current = false; view.destroy(); editor.current = null; };
  }, []);
  const line = goTo?.line, asked = goTo?.asked;
  useEffect(() => {
    const view = editor.current;
    if (!view || !line) return;
    const { from } = view.state.doc.line(Math.min(line, view.state.doc.lines));
    view.dispatch({ selection: { anchor: from }, effects: EditorView.scrollIntoView(from, { y: 'center' }) });
    view.focus();
    callbacks.current.onShown?.();
  }, [line, asked]);
  return <div className="cp-code" ref={host} />;
}
